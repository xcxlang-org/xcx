//! Regression: malformed JSON request bodies are rejected with 400.
//!
//! Contract under test (json_http.md, "JSON in HTTP Requests"): the
//! handler's `req` carries `"body": { ... }` — a JSON value. A non-empty
//! body declared as `application/json` that fails the strict JSON parse
//! is a client error answered 400 before hooks and the handler run (the
//! same pre-handler boundary as the documented 413). Bodies without the
//! declared media type keep the legacy raw-string intake, and an empty
//! body is not malformed — GET/DELETE-style requests carry none.

use crate::common::{write_source, EXE};

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const JIT_PORTS: [u16; 4] = [48414, 48424, 48434, 48444];
const NOJIT_PORTS: [u16; 4] = [48514, 48524, 48534, 48544];

fn server_source(port: u16) -> String {
    format!(
        r#"
fiber handle_echo(json: req -> json) {{
    json: body;
    req.bind("body", body);
    yield net.respond(200, body);
    return <<< {{}} >>>;
}}

fiber handle_404(json: req -> json) {{
    yield net.respond(404, <<< {{}} >>>);
    return <<< {{}} >>>;
}}

serve: api {{
    host = "127.0.0.1",
    port = {port},
    routes = [
        "POST /echo" :: handle_echo,
        "*"          :: handle_404
    ]
}}
"#
    )
}

/// Spawns the server (with optional CLI flags) on the first candidate port
/// it can actually bind and serve on. Kills and retries the next port if
/// the process exits early.
fn spawn_server(name: &str, port: u16, extra: &[&str]) -> (PathBuf, Child, u16) {
    for port in port..port + 4 {
        let file = write_source(name, &server_source(port));
        let mut child = Command::new(EXE)
            .args(extra)
            .arg(&file)
            .current_dir(file.parent().unwrap())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn xcx binary");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline {
            if let Some(_status) = child.try_wait().expect("poll server") {
                break; // exited early — port was taken by something else
            }
            if TcpStream::connect_timeout(
                &format!("127.0.0.1:{port}").parse().unwrap(),
                Duration::from_millis(250),
            )
            .is_ok()
            {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if ready {
            return (file, child, port);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    panic!("could not start the body-validation HTTP server on any candidate port");
}

/// Sends a POST with an explicit body and content type, returns (status, body).
fn post_typed(port: u16, body: &str, content_type: Option<&str>) -> (u16, String) {
    let mut stream =
        TcpStream::connect(("127.0.0.1", port)).expect("connect to body-validation server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let ct_line = content_type
        .map(|ct| format!("Content-Type: {ct}\r\n"))
        .unwrap_or_default();
    let head = format!(
        "POST /echo HTTP/1.1\r\nHost: 127.0.0.1\r\n{ct_line}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body.as_bytes()).unwrap();

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, response)
}

fn post(port: u16, body: &str) -> (u16, String) {
    post_typed(port, body, Some("application/json"))
}

/// One server instance: every malformed flavor is answered 400 before the
/// handler runs; valid JSON round-trips and an empty body still reaches
/// the handler; the server keeps serving throughout.
fn assert_body_validation(name: &str, port: u16, extra: &[&str]) {
    let (_file, mut child, port) = spawn_server(name, port, extra);

    let malformed = [
        "{",
        "{\"a\":",
        "[1,2",
        "{\"nan\":NaN,\"inf\":Infinity}",
        "{\"n1\":1e400}",
        "not json at all",
    ];
    for body in malformed {
        let (status, response) = post(port, body);
        assert_eq!(status, 400, "malformed body {body:?} must be rejected with 400: {response}");
        assert!(
            response.contains("malformed JSON body"),
            "the 400 must carry the malformed-body diagnostic: {response}"
        );
    }

    // Valid JSON round-trips through the handler untouched.
    let (status, response) = post(port, "{\"a\":1}");
    assert_eq!(status, 200, "valid JSON must reach the handler: {response}");
    assert!(
        response.contains("\"a\":1") || response.contains("\"a\": 1"),
        "the handler must see the parsed body, got: {response}"
    );

    // Raw multibyte UTF-8 must survive the whole pipeline byte-for-byte:
    // request intake, strict parse, json storage, response serialization.
    let emoji = "{\"e\":\"\u{1F600}\"}";
    let (status, response) = post(port, emoji);
    assert_eq!(status, 200, "raw UTF-8 body must be accepted: {response}");
    assert!(
        response.contains('\u{1F600}'),
        "raw multibyte UTF-8 must round-trip byte-for-byte, got: {response}"
    );

    // Without the declared media type the legacy raw-string intake holds:
    // a malformed body is passed through, not rejected.
    let (status, response) = post_typed(port, "{", None);
    assert_eq!(
        status, 200,
        "a malformed body without a JSON content type must not be rejected: {response}"
    );

    // An empty body is not malformed.
    let (status, response) = post(port, "");
    assert_eq!(status, 200, "an empty body must not be rejected as malformed: {response}");

    // The rejected requests must not have hurt the server.
    let (status, response) = post(port, "{\"after\":true}");
    assert_eq!(status, 200, "server must keep serving after 400 rejections: {response}");

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn malformed_json_bodies_are_rejected_jit() {
    assert_body_validation("serve_body_validation_jit", JIT_PORTS[0], &[]);
}

#[test]
fn malformed_json_bodies_are_rejected_nojit() {
    assert_body_validation("serve_body_validation_nojit", NOJIT_PORTS[0], &["--no-jit"]);
}
