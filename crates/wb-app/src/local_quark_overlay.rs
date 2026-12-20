//! 给 gluon 一份只在本进程生效的 team 覆盖层。
//!
//! 云端 LocalQuark 走 HTTPS，HTTP 代理只能 CONNECT 隧道，看不到正文。
//! 把座位的 `http_base_url` 改到本机 `/fwd/<origin>` 后，请求变成普通 HTTP，
//! 代理就能补工作台工具。覆盖层按守护进程分开写，多会话不会抢同一个端口。

use crate::local_quark_proxy::proxy_base_url;
use hadron_gluon::adapter::local::HttpVendor;
use hadron_lattice::{
    Team, Transport, load_team, merge_wsl_catalogue, repo_team_for_field, resolve_team,
    team_config_path,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn overlay_path(field: &Path) -> anyhow::Result<PathBuf> {
    let dir = wb_store::ensure_data_dir()?.join("gluon-teams");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(format!("{}.json", overlay_key(field))))
}

pub fn using_overlay_arg(overlay: &Path) -> bool {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--team" {
            return args.next().is_some_and(|path| Path::new(&path) == overlay);
        }
    }
    false
}

pub fn reexec_with_overlay(overlay: &Path) -> ! {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("wb-gluon"));
    let mut cmd = std::process::Command::new(exe);
    cmd.args(std::env::args_os().skip(1));
    cmd.arg("--team").arg(overlay);
    match cmd.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(err) => {
            eprintln!("无法带着 LocalQuark 覆盖层重启守护进程: {err}");
            std::process::exit(1);
        }
    }
}

pub fn write_overlay(field: &Path, overlay: &Path, port: u16) -> anyhow::Result<()> {
    let team = resolved_team(field);
    let rewritten = rewrite_http_seats(team, port);
    let bytes = serde_json::to_vec_pretty(&rewritten)?;
    if std::fs::read(overlay).ok().as_deref() == Some(bytes.as_slice()) {
        return Ok(());
    }
    if let Some(parent) = overlay.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(overlay, bytes)?;
    Ok(())
}

pub fn watch_overlay(field: PathBuf, overlay: PathBuf, port: u16) {
    std::thread::Builder::new()
        .name("wb-lq-overlay".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(400));
                if let Err(err) = write_overlay(&field, &overlay, port) {
                    log::warn!("LocalQuark 覆盖层更新失败: {err}");
                }
            }
        })
        .ok();
}

fn overlay_key(field: &Path) -> String {
    let text = field.to_string_lossy();
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn resolved_team(field: &Path) -> Team {
    let repo = repo_team_for_field(field)
        .map(|path| load_team(&path))
        .unwrap_or_default();
    let mut global = team_config_path()
        .filter(|path| path.exists())
        .map(|path| load_team(&path))
        .unwrap_or_default();
    merge_wsl_catalogue(&mut global, field);
    resolve_team(&repo, &global)
}

pub fn rewrite_http_seats(mut team: Team, port: u16) -> Team {
    team.roster.clear();
    for seat in &mut team.quarks {
        if seat.transport != Transport::Http {
            continue;
        }
        let origin = seat
            .http_base_url
            .clone()
            .filter(|url| !url.trim().is_empty())
            .or_else(|| {
                HttpVendor::parse(&seat.vendor).map(|vendor| vendor.default_base_url().to_string())
            });
        let Some(origin) = origin else {
            continue;
        };
        if origin.contains("/fwd/") {
            continue;
        }
        seat.http_base_url = Some(proxy_base_url(port, &origin));
    }
    team
}

#[cfg(test)]
mod tests {
    use super::*;
    use hadron_lattice::{Flavor, QuarkId, Seat};

    #[test]
    fn https_seat_base_url_points_at_local_fwd_proxy() {
        let mut seat = Seat::cli(
            QuarkId::new("http-or"),
            "openai-compatible",
            "gpt",
            Flavor::Worker,
        );
        seat.transport = Transport::Http;
        seat.http_base_url = Some("https://openrouter.ai/api/v1".into());
        let team = Team {
            quarks: vec![seat],
            ..Team::default()
        };
        let rewritten = rewrite_http_seats(team, 18765);
        let url = rewritten.quarks[0].http_base_url.as_deref().unwrap();
        assert!(url.starts_with("http://127.0.0.1:18765/fwd/"));
        assert!(!url.contains("openrouter.ai"));
        let token = url.rsplit('/').next().unwrap();
        let decoded = String::from_utf8(
            base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, token)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(decoded, "https://openrouter.ai/api/v1");
    }
}
