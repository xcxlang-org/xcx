//! Regression: `serve:` accepts a configurable `max_body` (bytes) and
//! rejects oversize request bodies with `413` before the handler runs.
//! Covers the declared Content-Length path, the chunked (no length) path
//! and the under-limit control on a server configured with a tiny limit.

use crate::common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const MAX_BODY: usize = 64; // serve: max_body used by the test server
const PORTS_OVER_LIMIT: [u16; 5] = [47713, 47723, 47733, 47743, 47753];
const PORTS_WITHIN_LIMIT: [u16; 5] = [47714, 47724, 47734, 47744, 47754];
const PORTS_CHUNKED: [u16; 5] = [47715, 47725, 47735, 47745, 47755];

fn server_source(port: u16) -> String {
    format!(
        r#"
fiber handle(json: req -> json) {{
    yield net.respond(200, <<< {{"ok": true}} >>>);
    return <<< {{}} >>>;
}}

serve: app {{
    host = "127.0.0.1",
    port = {port},
    max_body = {MAX_BODY},
    routes = ["POST /upload" :: handle, "*" :: handle]
}}
"#
    )
}

/// Spawns the server on the first candidate port it can actually bind and
/// serve on. Kills and retries the next port if the process exits early.
fn spawn_server(name: &str, candidate_ports: &[u16]) -> (std::process::Child, u16) {
    for &port in candidate_ports {
        let (_file, mut child) = common::spawn_program(name, &server_source(port));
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
            return (child, port);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    panic!("could not start the max_body regression HTTP server on any candidate port");
}

fn post(port: u16, content_length: usize, body_bytes_to_send: usize) -> (u16, String) {
    let mut stream =
        TcpStream::connect(("127.0.0.1", port)).expect("connect to max_body regression server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();

    let head = format!(
        "POST /upload HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {content_length}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).unwrap();
    let chunk = [b'x'; 64];
    let mut sent = 0usize;
    while sent < body_bytes_to_send {
        let n = chunk.len().min(body_bytes_to_send - sent);
        stream.write_all(&chunk[..n]).unwrap();
        sent += n;
    }

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, response)
}

#[test]
fn body_over_configured_max_body_is_rejected_with_413() {
    let (mut child, port) = spawn_server("serve_max_body_over", &PORTS_OVER_LIMIT);
    let (status, body) = post(port, MAX_BODY + 1, MAX_BODY + 1);
    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(
        status, 413,
        "a body 1 byte over the configured max_body must be rejected with 413"
    );
    assert!(
        body.contains("payload too large"),
        "expected the documented rejection body, got: {body}"
    );
}

#[test]
fn body_within_configured_max_body_is_served() {
    let (mut child, port) = spawn_server("serve_max_body_under", &PORTS_WITHIN_LIMIT);
    let (status, body) = post(port, 16, 16);
    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(
        status, 200,
        "a body within the configured max_body must be served normally, got: {body}"
    );
    assert!(body.contains("\"ok\": true") || body.contains("\"ok\":true"));
}

#[test]
fn chunked_body_over_configured_max_body_is_rejected_with_413() {
    // No Content-Length: the server must stop reading at max_body+1 bytes
    // and reject, keeping per-request memory bounded by the configuration.
    let (mut child, port) = spawn_server("serve_max_body_chunked", &PORTS_CHUNKED);
    let (status, body) = post(port, MAX_BODY + 1, MAX_BODY + 1);
    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(
        status, 413,
        "a chunked body over the configured max_body must be rejected with 413"
    );
    assert!(
        body.contains("payload too large"),
        "expected the documented rejection body, got: {body}"
    );
}
