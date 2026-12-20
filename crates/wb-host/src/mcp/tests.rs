use super::frame::pull_message;
use super::http::parse_http_rpc_body;

#[test]
fn pulls_content_length_frame() {
    let body = br#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#;
    let mut buf = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    buf.extend_from_slice(body);
    let msg = pull_message(&mut buf).unwrap().unwrap();
    assert_eq!(msg["id"], 1);
    assert!(buf.is_empty());
}

#[test]
fn pulls_newline_json() {
    let mut buf = b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n".to_vec();
    let msg = pull_message(&mut buf).unwrap().unwrap();
    assert_eq!(msg["id"], 2);
}

#[test]
fn parses_json_and_sse_bodies() {
    let v = parse_http_rpc_body(
        r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#,
        "application/json",
        1,
    )
    .unwrap();
    assert_eq!(v["result"]["ok"], true);
    let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"n\":1}}\n\n";
    let v2 = parse_http_rpc_body(sse, "text/event-stream", 2).unwrap();
    assert_eq!(v2["result"]["n"], 1);
}
