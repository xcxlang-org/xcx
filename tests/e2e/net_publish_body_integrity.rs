//! The net client must send POST bodies verbatim. A hidden transform used to
//! replace the `contents_json` field with the literal string "[]" on every
//! POST whose URL contained "api/publish", silently corrupting PAX publishes.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

fn spawn_source(name: &str, source: &str) -> (String, i32) {
    let dir = std::env::temp_dir().join(format!("xcx_net_body_{}_{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{}.xcx", name));
    std::fs::write(&file, source).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg(&file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("failed to spawn xcx");
    let _ = std::fs::remove_dir_all(&dir);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

#[test]
fn publish_post_body_is_sent_verbatim() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
        let mut raw = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end;
        loop {
            let n = stream.read(&mut chunk).expect("read");
            raw.extend_from_slice(&chunk[..n]);
            if let Some(pos) = find_header_end(&raw) {
                header_end = pos + 4;
                break;
            }
            if n == 0 {
                header_end = raw.len();
                break;
            }
        }
        let text = String::from_utf8_lossy(&raw).into_owned();
        let content_length = text
            .to_ascii_lowercase()
            .split("\r\n")
            .find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().ok().unwrap_or(0)))
            .unwrap_or(0);
        let mut body = raw[header_end.min(raw.len())..].to_vec();
        while body.len() < content_length {
            let n = stream.read(&mut chunk).expect("read body");
            if n == 0 { break; }
            body.extend_from_slice(&chunk[..n]);
        }
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\nok");
        let _ = stream.flush();
        (text, String::from_utf8_lossy(&body).into_owned())
    });

    let manifest = "[{\"path\":\"./src/a.xcx\",\"content\":\"HELLO_MANIFEST\"}]";
    let manifest_xcx_string = format!("\"{}\"", manifest.replace('"', "\\\""));
    let source = format!(
        r#"
json: payload <<< {{"name": "", "contents_json": ""}} >>>;
payload.set("name", "p");
payload.set("contents_json", {});
net.request {{
    method = "POST",
    url = "http://127.0.0.1:{}/api?route=api/publish",
    body = payload,
    timeout = 10000,
}} as resp;
>! s(resp.ok);
"#,
        manifest_xcx_string, port
    );

    let (stdout, code) = spawn_source("publish_body", &source);
    let (raw, body) = server.join().expect("server thread");

    assert_eq!(code, 0, "script must succeed: {stdout}");
    assert!(stdout.contains("true"), "client must report ok: {stdout}");
    assert!(
        body.contains(&format!("\"contents_json\":\"{}\"", manifest.replace('"', "\\\""))),
        "publish body must carry the manifest verbatim, got: {body}"
    );
    assert!(
        !body.contains("\"contents_json\":\"[]\""),
        "publish body must not be rewritten to [], got: {body}"
    );
    let _ = raw;
}
