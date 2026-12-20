//! 常驻 wb-asr 的一行协议。

use super::{AskFail, RESULT_TIMEOUT, Worker};
use anyhow::anyhow;
use std::io::Write;
use std::sync::mpsc;

pub(super) fn ask(worker: &mut Worker, wav: &str) -> Result<String, AskFail> {
    if wav.chars().any(|ch| ch == '\n' || ch == '\r') {
        return Err(AskFail::Recognize(anyhow!("录音路径无效")));
    }
    writeln!(worker.stdin, "{wav}").map_err(|err| AskFail::Process(anyhow!(err)))?;
    worker
        .stdin
        .flush()
        .map_err(|err| AskFail::Process(anyhow!(err)))?;
    match worker.lines.recv_timeout(RESULT_TIMEOUT) {
        Ok(line) => parse_asr_line(&line),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(AskFail::Process(anyhow!("wb-asr 转写超时"))),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err(AskFail::Process(anyhow!("wb-asr 已退出")))
        }
    }
}

pub(super) fn parse_asr_line(line: &str) -> Result<String, AskFail> {
    let line = line.trim();
    if let Some(text) = line.strip_prefix('+') {
        return Ok(text.trim().to_string());
    }
    if let Some(err) = line.strip_prefix('-') {
        let err = err.trim();
        let err = if err.is_empty() {
            "语音转写失败"
        } else {
            err
        };
        return Err(AskFail::Recognize(anyhow!(err.to_string())));
    }
    Err(AskFail::Process(anyhow!(
        "wb-asr 返回了无法识别的内容：{line}"
    )))
}

#[cfg(test)]
mod tests {
    use super::super::AskFail;
    use super::parse_asr_line;

    #[test]
    fn protocol_separates_text_from_errors() {
        assert_eq!(parse_asr_line("+你好").unwrap(), "你好");
        assert_eq!(parse_asr_line("+\n").unwrap(), "");
        match parse_asr_line("-录音不存在") {
            Err(AskFail::Recognize(err)) => assert!(err.to_string().contains("录音不存在")),
            other => panic!("expected a recognition error, got {other:?}"),
        }
        assert!(matches!(parse_asr_line("READY"), Err(AskFail::Process(_))));
    }
}
