use super::*;

#[test]
fn strip_ansi_keeps_text() {
    assert_eq!(io::strip_ansi("a\u{1b}[31mred\u{1b}[0m"), "ared");
}

#[test]
fn pty_echo_roundtrip() {
    let reg = TerminalRegistry::default();
    let id = reg.open("cmd", None).expect("open pty");
    let out = reg.send(&id, "echo wb-pty-ok").expect("send");
    assert!(
        out.contains("wb-pty-ok"),
        "pty output missing marker: {out}"
    );
    assert!(reg.close(&id));
}
