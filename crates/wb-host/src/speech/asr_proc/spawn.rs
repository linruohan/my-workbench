//! 启动常驻 wb-asr 并等待 READY。

use super::{READY_TIMEOUT, Worker, WorkerKey, mark_unsupported, serve_unsupported};
use anyhow::{Context, Result};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub(super) fn spawn_worker(key: &WorkerKey) -> Result<Worker> {
    if serve_unsupported() {
        anyhow::bail!("wb-asr 不支持常驻模式，请重新构建 {}", key.bin.display());
    }
    let mut cmd = Command::new(&key.bin);
    cmd.arg("--model")
        .arg(&key.model)
        .arg("--tokens")
        .arg(&key.tokens)
        .arg("--language")
        .arg(&key.language)
        .arg("--serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().context("启动 wb-asr 失败")?;
    let stdout = child.stdout.take().context("wb-asr stdout")?;
    let stderr = child.stderr.take();
    let stdin = child.stdin.take().context("wb-asr stdin")?;
    let notes = Arc::new(Mutex::new(String::new()));
    if let Some(stderr) = stderr {
        let notes = notes.clone();
        let _ = thread::Builder::new()
            .name("wb-asr-err".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    log::warn!("wb-asr: {line}");
                    if let Ok(mut buf) = notes.lock()
                        && buf.len() < 4_000
                    {
                        buf.push_str(&line);
                        buf.push('\n');
                    }
                }
            });
    }
    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("wb-asr-out".into())
        .spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

    if let Err(err) = wait_ready(&rx) {
        let _ = child.kill();
        let _ = child.wait();
        // The stderr thread exits once the pipe closes. Give it a moment to
        // append the line that explains a missing `--serve` flag.
        thread::sleep(Duration::from_millis(30));
        let extra = notes
            .lock()
            .ok()
            .map(|buf| buf.trim().to_string())
            .unwrap_or_default();
        if extra.contains("未知参数") {
            mark_unsupported();
            anyhow::bail!("wb-asr 不支持常驻模式，请重新构建 {}", key.bin.display());
        }
        if extra.is_empty() {
            return Err(err);
        }
        anyhow::bail!("{err:#}：{extra}");
    }

    Ok(Worker {
        key: key.clone(),
        child,
        stdin,
        lines: rx,
    })
}

fn wait_ready(lines: &Receiver<String>) -> Result<()> {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            anyhow::bail!("wb-asr 加载模型超时");
        }
        match lines.recv_timeout(left) {
            Ok(line) if line.trim() == "READY" => return Ok(()),
            Ok(line) => log::info!("wb-asr: {line}"),
            Err(mpsc::RecvTimeoutError::Timeout) => anyhow::bail!("wb-asr 加载模型超时"),
            Err(mpsc::RecvTimeoutError::Disconnected) => anyhow::bail!("wb-asr 在就绪前退出"),
        }
    }
}
