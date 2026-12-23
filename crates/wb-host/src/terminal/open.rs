//! 打开 PTY 会话或独立 Alacritty 窗口。

use super::io::pump_term;
use super::shell::{interactive_shell, resolve_terminal_shell};
use super::*;
use crate::shell::{scrubbed_agent_env, which_bin};
use anyhow::Result;
use portable_pty::{PtySize, native_pty_system};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use uuid::Uuid;

impl TerminalRegistry {
    pub fn open(&self, shell: &str, cwd: Option<&Path>) -> Result<String> {
        let cwd = cwd
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let shell_label = resolve_terminal_shell(shell);
        if shell_label.eq_ignore_ascii_case("alacritty") {
            return self.open_alacritty(&cwd);
        }
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: 32,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| anyhow::anyhow!("无法创建 PTY：{e}"))?;
        let mut cmd = interactive_shell(&shell_label);
        cmd.cwd(cwd.as_os_str());
        cmd.env_clear();
        let cwd_s = cwd.display().to_string();
        for (k, v) in scrubbed_agent_env(Some(&cwd_s), Some(&cwd_s)) {
            cmd.env(k, v);
        }
        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| anyhow::anyhow!("无法在 PTY 中启动 shell：{e}"))?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| anyhow::anyhow!("无法读取 PTY：{e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| anyhow::anyhow!("无法写入 PTY：{e}"))?;
        let writer = Arc::new(Mutex::new(writer));
        let id = Uuid::new_v4().to_string();
        let buffer = Arc::new(Mutex::new(String::new()));
        let pump_buf = buffer.clone();
        let pump_writer = writer.clone();
        let pump_id = id.clone();
        thread::spawn(move || pump_term(pump_id, &mut reader, pump_buf, pump_writer));
        thread::sleep(Duration::from_millis(120));
        let mut map = self.inner.lock().unwrap();
        map.insert(
            id.clone(),
            TerminalSession {
                shell: shell_label,
                cwd,
                buffer,
                writer: Some(writer),
                child: Some(child),
                master: Some(pair.master),
                slave: Some(pair.slave),
                closed: false,
            },
        );
        Ok(id)
    }

    fn open_alacritty(&self, cwd: &Path) -> Result<String> {
        let bin = which_bin("alacritty").unwrap_or_else(|| "alacritty".to_string());
        std::process::Command::new(&bin)
            .arg("--working-directory")
            .arg(cwd)
            .spawn()
            .map_err(|err| anyhow::anyhow!("无法打开 Alacritty：{err}"))?;
        let id = Uuid::new_v4().to_string();
        let buffer = Arc::new(Mutex::new(
            "已在独立的 Alacritty 窗口中打开。输入请在那个窗口里进行。\n".to_string(),
        ));
        let mut map = self.inner.lock().unwrap();
        map.insert(
            id.clone(),
            TerminalSession {
                shell: "alacritty".into(),
                cwd: cwd.to_path_buf(),
                buffer,
                writer: None,
                child: None,
                master: None,
                slave: None,
                closed: true,
            },
        );
        Ok(id)
    }
}
