//! Regression: a fatal raised while serving a request is contained at the
//! request boundary.
//!
//! Contract under test (errors_halt.md: an uncaught halt in an HTTP
//! handler ends with the automatic 500):
//! - a handler raising `halt.fatal` (SSRF guard via `net.get`, JSON R305
//!   via `json.parse`) is answered with the automatic 500;
//! - an `on halt.fatal` arm in a handler still runs for cleanup, then the
//!   request ends with the automatic 500;
//! - the process keeps serving every later request — a single request can
//!   never kill the server;
//! - the same containment holds in JIT and interpreter mode.
//!
//! The SSRF guard validates the URL before any network I/O, so the test
//! performs no actual network access.

use crate::common::{write_source, EXE};

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Disjoint from every other scenario's pool (see serve_workers.rs): tests
/// run in parallel inside one binary and a readiness check cannot tell two
/// of our servers apart, so a shared port would let one test talk to
/// another test's server.
const JIT_PORTS: [u16; 4] = [48014, 48024, 48034, 48044];
const NOJIT_PORTS: [u16; 4] = [48114, 48124, 48134, 48144];

fn server_source(port: u16) -> String {
    format!(
        r#"
fiber handle_health(json: req -> json) {{
    yield net.respond(200, <<< {{"status": "ok"}} >>>);
    return <<< {{}} >>>;
}}

fiber handle_ssrf(json: req -> json) {{
    json: r = yield net.get("http://169.254.169.254/latest/meta-data/");
    yield net.respond(200, <<< {{"status": "reachable"}} >>>);
    return <<< {{}} >>>;
}}

fiber handle_parse(json: req -> json) {{
    json: bad = json.parse("{{ definitely not json");
    yield net.respond(200, <<< {{"status": "parsed"}} >>>);
    return <<< {{}} >>>;
}}

fiber handle_fatal_arm(json: req -> json) {{
    json: r = yield net.get("http://169.254.169.254/");
    yield net.respond(200, <<< {{"status": "reachable"}} >>>);
    return <<< {{}} >>>;

on halt.fatal;
    >! "cleanup ran";
end
}}

serve: api {{
    host = "127.0.0.1",
    port = {port},
    routes = [
        "GET /health"     :: handle_health,
        "GET /fatal-ssrf" :: handle_ssrf,
        "GET /fatal-parse" :: handle_parse,
        "GET /fatal-arm"  :: handle_fatal_arm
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
    panic!("could not start the fatal-containment HTTP server on any candidate port");
}

fn get(port: u16, path: &str) -> (u16, String) {
    let mut stream =
        TcpStream::connect(("127.0.0.1", port)).expect("connect to fatal-containment server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let head =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, response)
}

/// One server instance, full containment matrix: every fatal flavor is
/// answered 500 and the server must still serve /health after each one.
fn assert_containment(name: &str, port: u16, extra: &[&str]) {
    let (_file, mut child, port) = spawn_server(name, port, extra);

    let (before, body) = get(port, "/health");
    assert_eq!(before, 200, "server must be up before the fatal: {body}");

    // SSRF guard (net FFI fatal) in a handler.
    let (status, body) = get(port, "/fatal-ssrf");
    assert_eq!(status, 500, "SSRF fatal must surface as the automatic 500: {body}");
    let (status, body) = get(port, "/health");
    assert_eq!(status, 200, "server must survive an SSRF fatal in a handler: {body}");

    // JSON R305 fatal in a handler.
    let (status, body) = get(port, "/fatal-parse");
    assert_eq!(status, 500, "R305 fatal must surface as the automatic 500: {body}");
    let (status, body) = get(port, "/health");
    assert_eq!(status, 200, "server must survive an R305 fatal in a handler: {body}");

    // `on halt.fatal` arm: the request still ends 500, the server survives.
    let (status, body) = get(port, "/fatal-arm");
    assert_eq!(status, 500, "a fatal with an on halt.fatal arm must still end the request with 500: {body}");
    let (status, body) = get(port, "/health");
    assert_eq!(status, 200, "server must survive a fatal that ran a recovery arm: {body}");

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn fatal_in_handler_is_contained_jit() {
    assert_containment("serve_fatal_containment_jit", JIT_PORTS[0], &[]);
}

#[test]
fn fatal_in_handler_is_contained_nojit() {
    assert_containment("serve_fatal_containment_nojit", NOJIT_PORTS[0], &["--no-jit"]);
}
