use crate::common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

struct ServerProcess(std::process::Child);

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn server_source(port: u16, instance: &str) -> String {
    format!(
        r#"
fiber block_all(json: req -> json) {{
    yield net.respond(401, <<< {{"error": "blocked"}} >>>);
    return <<< {{}} >>>;
}}

fiber set_stage_global(json: req -> json) {{
    req.set("stage", "global");
    return <<< {{}} >>>;
}}

fiber set_stage_one(json: req -> json) {{
    req.set("stage", "one");
    return <<< {{}} >>>;
}}

--- Responds 418 only when the marker it reads matches `expected` — the
--- response body certifies that an earlier hook wrote that marker.
--- Without the expected marker it passes through silently.
--- The expected value arrives via the req "expect" field, set by an
--- earlier hook on routes that use this as a terminator.
fiber echo_stage(json: req -> json) {{
    s: stage; req.bind("stage", stage);
    s: expected; req.bind("expect", expected);
    if (stage == expected AND stage != "") then
        yield net.respond(418, "{{\"seen\":\"" + stage + "\"}}");
    end
    return <<< {{}} >>>;
}}

fiber set_expect_global(json: req -> json) {{
    req.set("expect", "global");
    return <<< {{}} >>>;
}}

fiber set_expect_one(json: req -> json) {{
    req.set("expect", "one");
    return <<< {{}} >>>;
}}

fiber check_auth(json: req -> json) {{
    json: h; req.bind("headers", h);
    if (h.exists("authorization")) then
        return <<< {{}} >>>;
    end
    yield net.respond(401, <<< {{"error": "unauthorized"}} >>>);
    return <<< {{}} >>>;
}}

fiber handle_open(json: req -> json) {{
    yield net.respond(200, <<< {{"route": "open"}} >>>);
    return <<< {{}} >>>;
}}

fiber ready(json: req -> json) {{
    yield net.respond(200, "{instance}");
    return <<< {{}} >>>;
}}

serve: api {{
    host = "127.0.0.1",
    port = {port},
    before = [set_stage_global],
    routes = [
        "GET /__xcx_hooks_ready_{instance}" :: ready,
        "GET /open"  :: handle_open,
        "GET /block" :: handle_open @before(block_all),
        "GET /stage" :: handle_open @before(set_expect_global, echo_stage),
        "GET /multi" :: handle_open @before(set_stage_one, set_expect_one, echo_stage),
        "GET /users" :: handle_open @before(check_auth)
    ]
}}
"#
    )
}

fn spawn_server(name: &str) -> (ServerProcess, u16) {
    for _ in 0..5 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve hook test port");
        let port = listener.local_addr().unwrap().port();
        let instance = format!("{:032x}", rand::random::<u128>());
        let ready_path = format!("/__xcx_hooks_ready_{instance}");
        drop(listener);
        let (_file, child) = common::spawn_program(name, &server_source(port, &instance));
        let mut child = ServerProcess(child);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if child.0.try_wait().expect("poll server").is_some() {
                break;
            }
            if try_get(port, &ready_path, None).is_ok_and(|(status, response)| {
                status == 200 && response.split_once("\r\n\r\n").is_some_and(|(_, body)| body == instance)
            }) {
                return (child, port);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    panic!("could not start and identify the hooks regression HTTP server");
}

fn try_get(port: u16, path: &str, auth: Option<&str>) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(), Duration::from_millis(250),
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;

    let auth_line = auth
        .map(|v| format!("Authorization: {v}\r\n"))
        .unwrap_or_default();
    let head = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth_line}Connection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes())?;

    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "HTTP response has no valid status"))?;
    Ok((status, response))
}

fn get(port: u16, path: &str, auth: Option<&str>) -> (u16, String) {
    try_get(port, path, auth).expect("read complete hook test HTTP response")
}

#[test]
fn route_with_pass_through_hooks_reaches_handler() {
    let (_server, port) = spawn_server("serve_hooks_plain");
    let (status, body) = get(port, "/open", None);

    assert_eq!(
        status, 200,
        "pass-through hooks must not stop the chain: {body}"
    );
    assert!(
        body.contains("\"route\":\"open\"") || body.contains("\"route\": \"open\""),
        "the handler must have produced the response: {body}"
    );
}

#[test]
fn route_hook_that_responds_stops_chain_and_skips_handler() {
    let (_server, port) = spawn_server("serve_hooks_route_block");
    let (status, body) = get(port, "/block", None);

    assert_eq!(
        status, 401,
        "a responding @before hook must stop the chain: {body}"
    );
    assert!(
        body.contains("blocked"),
        "the response must come from the hook: {body}"
    );
    assert!(
        !body.contains("route"),
        "the handler must not have run: {body}"
    );
}

#[test]
fn route_hooks_run_after_global_hooks_and_share_req() {
    let (_server, port) = spawn_server("serve_hooks_order_global");
    let (status, body) = get(port, "/stage", None);

    assert_eq!(
        status, 418,
        "the route hook must observe the value written by the global hook: {body}"
    );
    assert!(
        body.contains("seen") && body.contains("global"),
        "the echoed marker must be the one written by the global hook: {body}"
    );
    assert!(
        !body.contains("route"),
        "the handler must not have run after a responding route hook: {body}"
    );
}

#[test]
fn route_hooks_run_in_declaration_order() {
    let (_server, port) = spawn_server("serve_hooks_order_route");
    let (status, body) = get(port, "/multi", None);

    assert_eq!(
        status, 418,
        "the second route hook must observe the value written by the first: {body}"
    );
    assert!(
        body.contains("seen") && body.contains("one"),
        "the echoed marker must be the one written by the first route hook: {body}"
    );
}

#[test]
fn auth_hook_blocks_without_header_and_passes_with_it() {
    let (_server, port) = spawn_server("serve_hooks_auth");
    let (blocked_status, blocked_body) = get(port, "/users", None);
    let (allowed_status, allowed_body) = get(port, "/users", Some("t"));

    assert_eq!(
        blocked_status, 401,
        "missing Authorization must be blocked by the @before hook: {blocked_body}"
    );
    assert!(blocked_body.contains("unauthorized"), "{blocked_body}");
    assert_eq!(
        allowed_status, 200,
        "present Authorization must pass the @before hook: {allowed_body}"
    );
    assert!(
        allowed_body.contains("\"route\":\"open\"") || allowed_body.contains("\"route\": \"open\""),
        "with the header present the handler must serve the response: {allowed_body}"
    );
}
