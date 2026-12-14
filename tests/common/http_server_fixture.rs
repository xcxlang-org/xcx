use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use super::fixture_process::FixtureProcess;

pub(super) fn start(mut command: Command, directory: &Path) -> (FixtureProcess, String) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve loopback port");
    let port = listener.local_addr().unwrap().port();
    let instance = format!("{:032x}", rand::random::<u128>());
    let base = format!("http://127.0.0.1:{port}");
    command.env("XCX_HTTP_SERVER_PORT", port.to_string());
    command.env("XCX_HTTP_SERVER_INSTANCE", &instance);
    drop(listener);
    let mut server = FixtureProcess::spawn(command, directory, "server");

    let agent = ureq::AgentBuilder::new().timeout(Duration::from_millis(500)).build();
    let readiness = format!("{base}/__xcx_http_server_suite_ready");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = server.try_wait() {
            panic!("HTTP server exited before readiness ({status}): {:?}", server.streams());
        }
        if agent.get(&readiness).call().is_ok_and(|response| {
            response.status() == 200 && response.into_string().is_ok_and(|body| body == instance)
        }) {
            return (server, base);
        }
        if Instant::now() >= deadline {
            panic!("HTTP server did not answer its readiness request: {:?}", server.streams());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
