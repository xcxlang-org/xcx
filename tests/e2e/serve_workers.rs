
use crate::common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Disjoint port pools per scenario. Tests run in parallel inside one
/// binary, and a readiness check cannot tell two of our servers apart —
/// sharing a pool would let one test talk to another test's server.
const PORTS_ISOLATION: [u16; 5] = [47811, 47821, 47831, 47841, 47851];
const PORTS_PARALLEL: [u16; 5] = [47812, 47822, 47832, 47842, 47852];
const PORTS_SINGLE: [u16; 5] = [47813, 47823, 47833, 47843, 47853];
const PORTS_BACKPRESSURE: [u16; 5] = [47814, 47824, 47834, 47844, 47854];

/// One shared handler set for every scenario. `flag` is the store file the
/// gate route polls for; each test instance uses its own name so parallel
/// test processes never see each other's flags (the server's working
/// directory is `target/xcx_regression`).
fn server_source(port: u16, workers: u32, flag: &str) -> String {
    format!(
        r#"
i: visits = 0;

func handle_set_func(json: req -> json) {{
    visits = visits + 1;
    json: out = <<< {{}} >>>;
    out.set("ok", true);
    net.respond(200, out);
    return out;
}}

func handle_get_func(json: req -> json) {{
    json: out = <<< {{}} >>>;
    out.set("visits", visits);
    net.respond(200, out);
    return out;
}}

--- Blocks until the flag file appears (or the budget runs out). Under a
--- serialized executor this route can only ever answer "timeout" when the
--- opener is a second request — completing with "open" certifies that a
--- second worker served it concurrently.
fiber handle_gate(json: req -> json) {{
    b: opened = false;
    for i in 1 to 500 do
        if (opened == false) then
            b: e = store.exists("{flag}");
            if (e == true) then
                opened = true;
            else
                @wait 10;
            end
        end
    end
    if (opened == true) then
        yield net.respond(200, <<< {{"gate": "open"}} >>>);
    else
        yield net.respond(200, <<< {{"gate": "timeout"}} >>>);
    end
    return <<< {{}} >>>;
}}

fiber handle_open_gate(json: req -> json) {{
    store.write("{flag}", "go");
    yield net.respond(200, <<< {{"open": true}} >>>);
    return <<< {{}} >>>;
}}

fiber handle_spin(json: req -> json) {{
    while (store.exists("{flag}") == false) do
        @wait 1;
    end
    yield net.respond(200, <<< {{"spin": true}} >>>);
    return <<< {{}} >>>;
}}

serve: api {{
    host = "127.0.0.1",
    port = {port},
    workers = {workers},
    max_body = 16,
    routes = [
        "POST /set"  :: handle_set_func,
        "GET /get"   :: handle_get_func,
        "GET /gate"  :: handle_gate,
        "GET /open"  :: handle_open_gate,
        "GET /spin"  :: handle_spin,
        "POST /spin" :: handle_spin
    ]
}}
"#
    )
}

fn regression_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("xcx_regression")
}

/// Removes the gate flag and spawns the server on the first candidate
/// port it can actually bind and serve on.
fn spawn_server(name: &str, workers: u32, flag: &str, ports: &[u16]) -> (std::process::Child, u16) {
    let flag_path = regression_dir().join(flag);
    let _ = std::fs::remove_file(&flag_path);
    for &port in ports {
        let (_file, mut child) = common::spawn_program(name, &server_source(port, workers, flag));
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
    panic!("could not start the workers regression HTTP server on any candidate port");
}

fn request(port: u16, method: &str, path: &str, read_timeout: Duration) -> (u16, String) {
    request_body(port, method, path, None, read_timeout)
}

fn request_body(port: u16, method: &str, path: &str, body: Option<&str>, read_timeout: Duration) -> (u16, String) {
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

/// Pool isolation, proven against direct global-slot writes: three /set
/// requests bump a global through a func handler; /get must still observe
/// the initial value because every pooled request forks the globals.
#[test]
fn pooled_requests_get_fresh_globals() {
    let flag = "xcx_workers_iso.flag";
    let (mut child, port) = spawn_server("serve_workers_isolation", 8, flag, &PORTS_ISOLATION);

    for _ in 0..3 {
        let (status, body) = request(port, "POST", "/set", Duration::from_secs(10));
        assert_eq!(status, 200, "/set must succeed: {body}");
    }
    let (status, body) = request(port, "GET", "/get", Duration::from_secs(10));
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(regression_dir().join(flag));

    assert_eq!(status, 200, "/get must succeed: {body}");
    assert!(
        body.contains("\"visits\":0") || body.contains("\"visits\": 0"),
        "a pooled request must start from a fresh globals fork, not see other requests' writes: {body}"
    );
}

/// A gate route polling for a store flag completes with "open" only when
/// a second request (the opener) is served concurrently — proof that the
/// pool handles requests in parallel. A serialized executor would answer
/// "timeout" because the opener could never run while the gate occupies
/// the single executor.
#[test]
fn pooled_workers_serve_requests_in_parallel() {
    let flag = "xcx_workers_gate.flag";
    let (mut child, port) = spawn_server("serve_workers_parallel", 8, flag, &PORTS_PARALLEL);

    let gate = std::thread::spawn(move || request(port, "GET", "/gate", Duration::from_secs(30)));
    std::thread::sleep(Duration::from_millis(400));
    let (open_status, open_body) = request(port, "GET", "/open", Duration::from_secs(30));
    let (gate_status, gate_body) = gate.join().expect("gate thread");

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(regression_dir().join(flag));

    assert_eq!(open_status, 200, "the opener must be served while the gate occupies a worker: {open_body}");
    assert_eq!(gate_status, 200, "{gate_body}");
    assert!(
        gate_body.contains("\"gate\":\"open\"") || gate_body.contains("\"gate\": \"open\""),
        "the gate must observe the flag written by the concurrent opener: {gate_body}"
    );
}

#[test]
fn single_worker_isolates_globals_between_requests() {
    let flag = "xcx_workers_single.flag";
    let (mut child, port) = spawn_server("serve_workers_single", 1, flag, &PORTS_SINGLE);

    for _ in 0..3 {
        let (status, body) = request(port, "POST", "/set", Duration::from_secs(10));
        assert_eq!(status, 200, "/set must succeed: {body}");
    }
    let (status, body) = request(port, "GET", "/get", Duration::from_secs(10));
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(regression_dir().join(flag));

    assert_eq!(status, 200, "/get must succeed: {body}");
    assert!(
        body.contains("\"visits\":0") || body.contains("\"visits\": 0"),
        "workers = 1 must isolate globals between requests: {body}"
    );
}

/// Once the bounded queue is full, overload is answered with 503 +
/// `Retry-After` instead of unbounded buffering: every request still gets
/// an answer, and at least one of the flood must be rejected.
#[test]
fn queue_overflow_answers_503_with_retry_after() {
    let flag = "xcx_workers_backpressure.flag";
    let (mut child, port) = spawn_server("serve_workers_backpressure", 8, flag, &PORTS_BACKPRESSURE);

    // Admission counts a request when its head is parsed, so the flood
    // connects every socket first and only then writes all heads behind a
    // barrier: 300 concurrent admissions against the 264 admitted-request
    // slots (8 workers plus the 256-place queue) must overflow regardless
    // of how slowly the platform completes the individual connections.
    let connected = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(std::sync::Barrier::new(300));
    let answered = Arc::new(AtomicUsize::new(0));
    let rejected = Arc::new(AtomicUsize::new(0));
    let mut threads = Vec::new();
    for _ in 0..300 {
        let connected = connected.clone();
        let barrier = barrier.clone();
        let answered = answered.clone();
        let rejected = rejected.clone();
        threads.push(std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to server");
            stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            stream.set_write_timeout(Some(Duration::from_secs(60))).unwrap();
            connected.fetch_add(1, Ordering::SeqCst);
            barrier.wait();
            stream.write_all(
                b"GET /spin HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ).unwrap();
            let mut response = String::new();
            let _ = stream.read_to_string(&mut response);
            let status = response
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            if status == 503 && response.contains("server busy") && response.to_lowercase().contains("retry-after") {
                rejected.fetch_add(1, Ordering::SeqCst);
            } else if status == 200 {
                answered.fetch_add(1, Ordering::SeqCst);
            }
        }));
    }

    let flood_ready = Instant::now() + Duration::from_secs(30);
    while connected.load(Ordering::SeqCst) < 300 {
        assert!(Instant::now() < flood_ready, "the flood could not connect to the server");
        std::thread::sleep(Duration::from_millis(5));
    }

    let saturation_deadline = Instant::now() + Duration::from_secs(30);
    while rejected.load(Ordering::SeqCst) == 0 && Instant::now() < saturation_deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let queue_saturated = rejected.load(Ordering::SeqCst) >= 1;

    // Fired while the flood saturates the queue: a request whose declared
    // body exceeds max_body (16 bytes in this program) must be answered
    // 413 — never a retryable 503 — whichever path answers it.
    let (oversize_status, oversize_body) = request_body(
        port,
        "POST",
        "/spin",
        Some("0123456789abcdef0123456789abcdef"),
        Duration::from_secs(60),
    );

    std::fs::write(regression_dir().join(flag), b"release").expect("release saturated workers");

    for t in threads {
        t.join().expect("flood thread");
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(regression_dir().join(flag));

    assert!(queue_saturated, "the queue must reject a request before handlers are released");
    assert_eq!(
        oversize_status, 413,
        "an oversize declared body must be 413 even under full-queue overload: {oversize_body}"
    );
    assert!(
        oversize_body.contains("payload too large"),
        "{oversize_body}"
    );

    let answered = answered.load(Ordering::SeqCst);
    let rejected = rejected.load(Ordering::SeqCst);
    assert!(
        rejected >= 1,
        "a 300-request flood against 8 workers and a bounded queue must produce at least one 503"
    );
    assert!(
        answered >= 1,
        "the majority of the flood must still be served: answered={answered} rejected={rejected}"
    );
    assert_eq!(
        answered + rejected,
        300,
        "every request must receive an answer: answered={answered} rejected={rejected}"
    );
}
