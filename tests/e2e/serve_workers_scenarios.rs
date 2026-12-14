//! Regression: worker-pool interaction scenarios beyond the basic
//! contract in `serve_workers.rs`.
//!
//! Contract under test (all under `workers >= 2`):
//! - hook chains keep their ordering, req-sharing and short-circuit
//!   semantics when hooks run on the request's globals fork;
//! - unmatched routes answer 404, a handler that never responds falls
//!   back to 500, and an oversize declared body is rejected 413 before
//!   the handler runs;
//! - a handler calling its own server over loopback completes — the
//!   serialized pre-workers server deadlocked on exactly this shape;
//! - a store path violation inside a pooled handler surfaces the fatal at
//!   the request boundary: diagnostic on stderr, automatic 500, the
//!   process keeps serving;
//! - `workers = 0` / `workers = 300` refuse to start the server with a
//!   fatal instead of exiting successfully.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Disjoint port pools per scenario (same rationale as serve_workers.rs).
const PORTS_HOOKS: [u16; 5] = [47815, 47825, 47835, 47845, 47855];
const PORTS_SELFCALL: [u16; 5] = [47816, 47826, 47836, 47846, 47856];
const PORTS_FATAL: [u16; 5] = [47817, 47827, 47837, 47847, 47857];

fn regression_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("xcx_regression")
}

fn request(port: u16, method: &str, path: &str, body: Option<&str>, read_timeout: Duration) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to server");
    stream.set_read_timeout(Some(read_timeout)).unwrap();
    stream.set_write_timeout(Some(read_timeout)).unwrap();
    let body = body.unwrap_or("");
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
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

/// Spawns the server with stderr piped (for fatal-diagnostics asserts)
/// and waits until the port accepts; returns the child and the port.
fn spawn_server_piped(name: &str, source: String, ports: &[u16]) -> (std::process::Child, u16) {
    for &port in ports {
        let file = regression_dir().join(format!("{name}.xcx"));
        std::fs::write(&file, source.replace("{port}", &port.to_string())).expect("write regression program");
        let mut child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg(&file)
            .current_dir(file.parent().unwrap())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn xcx binary");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline {
            if child.try_wait().expect("poll server").is_some() {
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
    panic!("could not start the scenario HTTP server on any candidate port");
}

fn hooks_source() -> String {
    r#"
fiber set_stage(json: req -> json) {
    req.set("stage", "global");
    return <<< {} >>>;
}

fiber echo_stage(json: req -> json) {
    s: stage;
    req.bind("stage", stage);
    if (stage == "global") then
        yield net.respond(418, <<< {"seen": "global"} >>>);
    end
    return <<< {} >>>;
}

fiber block_all(json: req -> json) {
    yield net.respond(401, <<< {"error": "blocked"} >>>);
    return <<< {} >>>;
}

fiber handle_echo(json: req -> json) {
    yield net.respond(200, <<< {"route": "echo"} >>>);
    return <<< {} >>>;
}

fiber handle_silent(json: req -> json) {
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = {port},
    workers = 4,
    max_body = 16,
    before = [set_stage],
    routes = [
        "GET /stage"  :: handle_echo @before(echo_stage),
        "GET /block"  :: handle_echo @before(block_all),
        "GET /echo"   :: handle_echo,
        "POST /echo"  :: handle_echo,
        "GET /silent" :: handle_silent
    ]
}
"#
    .to_string()
}

/// Hook chains, fallback statuses and the body limit under a pool of 4.
#[test]
fn hooks_fallbacks_and_body_limit_under_pool() {
    let (mut child, port) = spawn_server_piped("serve_scn_hooks", hooks_source(), &PORTS_HOOKS);

    let (stage_status, stage_body) = request(port, "GET", "/stage", None, Duration::from_secs(10));
    let (block_status, block_body) = request(port, "GET", "/block", None, Duration::from_secs(10));
    let (echo_status, echo_body) = request(port, "GET", "/echo", None, Duration::from_secs(10));
    let (missing_status, missing_body) = request(port, "GET", "/nope", None, Duration::from_secs(10));
    let (silent_status, silent_body) = request(port, "GET", "/silent", None, Duration::from_secs(10));
    let (too_big_status, too_big_body) = request(port, "POST", "/echo", Some("0123456789abcdef0123456789abcdef"), Duration::from_secs(10));

    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(stage_status, 418, "global-before → route-hook ordering and req sharing must survive the pool: {stage_body}");
    assert!(stage_body.contains("global"), "{stage_body}");
    assert_eq!(block_status, 401, "a responding route hook must stop the chain: {block_body}");
    assert!(!block_body.contains("route"), "the handler must not have run: {block_body}");
    assert_eq!(echo_status, 200, "{echo_body}");
    assert_eq!(missing_status, 404, "unmatched routes must answer 404 under the pool: {missing_body}");
    assert_eq!(silent_status, 500, "a handler that never responds must fall back to 500 under the pool: {silent_body}");
    assert_eq!(too_big_status, 413, "oversize declared bodies must be rejected 413 under the pool: {too_big_body}");
}

fn self_call_source() -> String {
    r#"
fiber inner(json: req -> json) {
    yield net.respond(200, <<< {"inner": true} >>>);
    return <<< {} >>>;
}

fiber outer(json: req -> json) {
    json: body <<< {"ping": 1} >>>;
    json: resp = net.post("http://127.0.0.1:{port}/inner", body);
    yield net.respond(200, resp);
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = {port},
    workers = 8,
    routes = [
        "GET /outer" :: outer,
        "POST /inner" :: inner
    ]
}
"#
    .to_string()
}

/// A pooled handler calling its own server over loopback completes: the
/// outer request occupies one worker while an inner request is served by
/// another. The serialized pre-workers server deadlocked on this shape
/// (bugs/2026-09-09_http_concurrent_request_state_race.md).
#[test]
fn pooled_handler_can_call_own_server() {
    let (mut child, port) = spawn_server_piped("serve_scn_selfcall", self_call_source(), &PORTS_SELFCALL);

    let (status, body) = request(port, "GET", "/outer", None, Duration::from_secs(15));

    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(status, 200, "the self-call must complete under the pool: {body}");
    assert!(body.contains("inner"), "the outer response must carry the inner call's body: {body}");
}

fn fatal_route_source() -> String {
    r#"
fiber boom(json: req -> json) {
    s: c = store.read("../secret.txt");
    yield net.respond(200, <<< {"ok": true} >>>);
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = {port},
    workers = 8,
    routes = [ "GET /boom" :: boom ]
}
"#
    .to_string()
}

/// A store path violation inside a pooled handler surfaces the fatal at
/// the request boundary (errors_halt.md: an uncaught halt in an HTTP
/// handler ends with the automatic 500): the diagnostic reaches stderr,
/// every such request is answered 500, and the process keeps serving.
/// Before the serve request boundary existed, this shape terminated the
/// whole process (the client hung until timeout when the handler thread
/// died silently).
#[test]
fn store_path_violation_in_pooled_handler_surfaces_as_500() {
    let (mut child, port) = spawn_server_piped("serve_scn_fatal", fatal_route_source(), &PORTS_FATAL);

    let (status, body) = request(port, "GET", "/boom", None, Duration::from_secs(10));
    assert_eq!(status, 500, "the fatal must surface as the automatic 500: {body}");
    let (status, body) = request(port, "GET", "/boom", None, Duration::from_secs(10));
    assert_eq!(
        status, 500,
        "a later request must still be answered after a contained fatal: {body}"
    );

    // Stop the server before draining stderr: reading the pipe blocks
    // until every write end closes, i.e. until the child exits.
    let _ = child.kill();
    let _ = child.wait();
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }

    assert!(
        stderr.contains("XCX Fatal:") && stderr.contains("Security violation"),
        "the fatal diagnostic must reach stderr: {stderr}"
    );
}

/// `workers` outside 1..=256 must refuse to start the server with a
/// fatal — nonzero exit, not a successful-looking no-op.
#[test]
fn workers_out_of_bounds_is_fatal() {
    for workers in [0, 300] {
        let source = format!(
            r#"
fiber h(json: req -> json) {{
    yield net.respond(200, <<< {{}} >>>);
    return <<< {{}} >>>;
}}

serve: api {{
    host = "127.0.0.1",
    port = {},
    workers = {},
    routes = [ "GET /" :: h ]
}}
"#,
            PORTS_HOOKS[0], workers
        );
        let file = regression_dir().join(format!("serve_scn_bounds_{workers}.xcx"));
        std::fs::write(&file, source).expect("write bounds program");
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg(&file)
            .current_dir(regression_dir())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .expect("spawn bounds program");

        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "workers = {workers} must refuse to start the server"
        );
        assert!(
            stderr.contains("'workers'"),
            "the bounds diagnostic must reach stderr: {stderr}"
        );
    }
}
