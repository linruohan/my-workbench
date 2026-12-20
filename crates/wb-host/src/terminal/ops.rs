//! 终端读写、列表、关闭与信号。

use super::io::strip_ansi;
use super::*;
use anyhow::{Result, bail};
use std::io::Write;
use std::thread;
use std::time::{Duration, Instant};

impl TerminalRegistry {
    pub fn paste(&self, id: &str, text: &str) -> Result<()> {
        if text.len() > 32_000 || text.contains('\0') {
            bail!("输入无效");
        }
        let text = text.replace("\r\n", "\n").replace('\n', "\r");
        self.write_bytes(id, text.as_bytes())
    }

    fn write_bytes(&self, id: &str, bytes: &[u8]) -> Result<()> {
        let mut writer = {
            let mut map = self.inner.lock().unwrap();
            let Some(session) = map.get_mut(id) else {
                bail!("终端不存在");
            };
            if session.closed || session.child.is_none() {
                bail!("终端已关闭");
            }
            session
                .writer
                .take()
                .ok_or_else(|| anyhow::anyhow!("终端已关闭"))?
        };
        let write_result = (|| -> Result<()> {
            writer.write_all(bytes)?;
            writer.flush()?;
            Ok(())
        })();
        {
            let mut map = self.inner.lock().unwrap();
            if let Some(session) = map.get_mut(id) {
                if write_result.is_ok() {
                    session.writer = Some(writer);
                }
            }
        }
        write_result
    }

    pub fn send(&self, id: &str, command: &str) -> Result<String> {
        if command.len() > 32_000 || command.contains('\0') {
            bail!("输入无效");
        }
        let mut bytes = command.as_bytes().to_vec();
        bytes.push(b'\r');
        self.write_bytes(id, &bytes)?;

        let started = Instant::now();
        let timeout = Duration::from_secs(8);
        let quiet = Duration::from_millis(400);
        let baseline = self.buffer_len(id);
        let mut last_len = baseline;
        let mut last_change = Instant::now();
        loop {
            thread::sleep(Duration::from_millis(60));
            let (len, alive) = {
                let map = self.inner.lock().unwrap();
                match map.get(id) {
                    Some(session) => (
                        session.buffer.lock().unwrap().len(),
                        session.child.is_some() && !session.closed,
                    ),
                    None => bail!("终端不存在"),
                }
            };
            if len != last_len {
                last_len = len;
                last_change = Instant::now();
            }
            let grew = len > baseline;
            let quiet_enough = grew && last_change.elapsed() >= quiet;
            if started.elapsed() >= timeout || quiet_enough || !alive {
                break;
            }
        }
        self.read(id)
    }

    pub fn read(&self, id: &str) -> Result<String> {
        let map = self.inner.lock().unwrap();
        let Some(session) = map.get(id) else {
            bail!("终端不存在");
        };
        let raw = session.buffer.lock().unwrap().clone();
        Ok(strip_ansi(&raw))
    }

    pub fn list(&self) -> Vec<TerminalInfo> {
        let map = self.inner.lock().unwrap();
        let mut v: Vec<_> = map
            .iter()
            .map(|(id, s)| TerminalInfo {
                id: id.clone(),
                shell: s.shell.clone(),
                cwd: s.cwd.display().to_string(),
                closed: s.closed || s.child.is_none(),
            })
            .collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    pub fn close(&self, id: &str) -> bool {
        let taken = {
            let mut map = self.inner.lock().unwrap();
            let Some(session) = map.get_mut(id) else {
                return false;
            };
            session.closed = true;
            session.writer.take();
            session.master.take();
            session.child.take()
        };
        if let Some(mut child) = taken {
            let _ = child.kill();
            let _ = child.wait();
        }
        true
    }

    pub fn signal(&self, id: &str, signal: &str) -> Result<String> {
        let kind = signal.trim().to_ascii_uppercase();
        if matches!(kind.as_str(), "SIGKILL" | "KILL" | "SIGTERM" | "TERM") {
            let child = {
                let mut map = self.inner.lock().unwrap();
                let Some(session) = map.get_mut(id) else {
                    bail!("终端不存在");
                };
                if session.closed {
                    bail!("终端已关闭");
                }
                session.closed = true;
                session.writer.take();
                session.master.take();
                session.child.take()
            };
            if let Some(mut child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Ok(format!("已结束终端进程 signal={kind}"));
        }
        let mut writer = {
            let mut map = self.inner.lock().unwrap();
            let Some(session) = map.get_mut(id) else {
                bail!("终端不存在");
            };
            if session.closed {
                bail!("终端已关闭");
            }
            session
                .writer
                .take()
                .ok_or_else(|| anyhow::anyhow!("终端已关闭"))?
        };
        let result = (|| -> Result<()> {
            writer.write_all(&[0x03])?;
            writer.flush()?;
            Ok(())
        })();
        {
            let mut map = self.inner.lock().unwrap();
            if let Some(session) = map.get_mut(id) {
                if result.is_ok() {
                    session.writer = Some(writer);
                }
            }
        }
        result?;
        Ok(format!("已发送 Ctrl+C（{kind}）"))
    }

    fn buffer_len(&self, id: &str) -> usize {
        self.inner
            .lock()
            .unwrap()
            .get(id)
            .map(|s| s.buffer.lock().unwrap().len())
            .unwrap_or(0)
    }
}
