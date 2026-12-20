//! 终端输出泵、截断与 ANSI 剥离。

use super::OUTPUT_LIMIT;
use std::io::Read;
use std::sync::{Arc, Mutex};

pub(super) fn pump_term(id: String, reader: &mut dyn Read, buffer: Arc<Mutex<String>>) {
    let _ = id;
    let mut buf = [0u8; 8 * 1024];
    let mut pending = Vec::new();
    loop {
        match reader.read(&mut buf) {
            Ok(0) => {
                let tail = take_text(&mut pending, true);
                if !tail.is_empty() {
                    append_limited(&buffer, &tail);
                }
                break;
            }
            Ok(n) => {
                pending.extend_from_slice(&buf[..n]);
                let chunk = take_text(&mut pending, false);
                if !chunk.is_empty() && !append_limited(&buffer, &chunk) {
                    break;
                }
            }
            Err(_) => {
                let tail = take_text(&mut pending, true);
                if !tail.is_empty() {
                    append_limited(&buffer, &tail);
                }
                break;
            }
        }
    }
}

pub(super) fn append_limited(buffer: &Mutex<String>, chunk: &str) -> bool {
    let mut guard = buffer.lock().unwrap();
    if guard.len() >= OUTPUT_LIMIT {
        return false;
    }
    let room = OUTPUT_LIMIT - guard.len();
    let take = room.min(chunk.len());
    guard.push_str(&chunk[..take]);
    true
}

pub(super) fn take_text(pending: &mut Vec<u8>, finish: bool) -> String {
    if pending.is_empty() {
        return String::new();
    }
    match std::str::from_utf8(pending) {
        Ok(s) => {
            let out = s.to_string();
            pending.clear();
            out
        }
        Err(err) => {
            let valid = err.valid_up_to();
            let out = String::from_utf8_lossy(&pending[..valid]).into_owned();
            if err.error_len().is_none() && !finish {
                pending.drain(..valid);
                out
            } else {
                let skip = valid + err.error_len().unwrap_or(1);
                let skip = skip.min(pending.len());
                pending.drain(..skip);
                out
            }
        }
    }
}

pub(super) fn strip_ansi(input: &str) -> String {
    let b = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == 0x1b {
            i += 1;
            if i < b.len() && b[i] == b'[' {
                i += 1;
                while i < b.len() && !b[i].is_ascii_alphabetic() && b[i] != b'@' && b[i] != b'~' {
                    i += 1;
                }
                if i < b.len() {
                    i += 1;
                }
                continue;
            }
            if i < b.len() && b[i] == b']' {
                i += 1;
                while i < b.len() && b[i] != 0x07 && b[i] != b'\\' {
                    i += 1;
                }
                if i < b.len() {
                    i += 1;
                }
                continue;
            }
            continue;
        }
        if b[i] < 0x20 && b[i] != b'\n' && b[i] != b'\r' && b[i] != b'\t' {
            i += 1;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\u{FFFD}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
