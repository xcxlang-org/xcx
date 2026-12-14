#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const PEER_TIMEOUT: Duration = Duration::from_secs(10);

struct ClientProcess(Child);

impl Drop for ClientProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
fn retained_bytes(child: &Child) -> u64 {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };

    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
    let result = unsafe {
        K32GetProcessMemoryInfo(child.as_raw_handle(), std::ptr::from_mut(&mut counters).cast(), size)
    };
    assert_ne!(result, 0, "{}", std::io::Error::last_os_error());
    counters.PrivateUsage as u64
}

#[cfg(target_os = "linux")]
fn retained_bytes(child: &Child) -> u64 {
    let status = std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap();
    let field = status.lines().find_map(|line| line.strip_prefix("RssAnon:")).unwrap();
    field.split_whitespace().next().unwrap().parse::<u64>().unwrap() * 1024
}

#[test]
fn repeated_http_responses_reuse_the_connection_in_both_execution_modes() {
    for flags in [&[][..], &["--no-jit"][..]] {
        let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = peer.server_addr().to_ip().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/runtime/http_response_retention.xcx");
        let mut client = ClientProcess(
            Command::new(env!("CARGO_BIN_EXE_xcx"))
                .args(flags)
                .arg(fixture)
                .env("XCX_HTTP_RETENTION_URL", format!("http://{address}"))
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );

        let suffix = "x".repeat(192 * 1024);
        #[cfg(any(windows, target_os = "linux"))]
        let mut checkpoints = Vec::new();
        for batch in [1..=32, 33..=288] {
            let batch_end = *batch.end();
            let mut connections = HashSet::new();
            let mut reuse_observed = false;
            for index in batch {
                let request = peer.recv_timeout(PEER_TIMEOUT).unwrap().expect("HTTP value request");
                assert_eq!(request.url(), "/value");
                let remote = *request.remote_addr().expect("HTTP peer address");
                reuse_observed |= !connections.insert(remote);
                let body = format!(r#"{{"id":7,"key_{index}_{suffix}":0}}"#);
                request.respond(tiny_http::Response::from_string(body)).unwrap();
            }

            let request = peer.recv_timeout(PEER_TIMEOUT).unwrap().expect("HTTP checkpoint request");
            assert_eq!(request.url(), "/checkpoint");
            let remote = *request.remote_addr().expect("HTTP peer address");
            reuse_observed |= !connections.insert(remote);
            assert!(
                reuse_observed,
                "{flags:?}: no TCP connection was reused in the batch ending at response {batch_end}"
            );
            #[cfg(any(windows, target_os = "linux"))]
            checkpoints.push(retained_bytes(&client.0));
            request.respond(tiny_http::Response::from_string(r#"{"id":7}"#)).unwrap();
        }

        let deadline = Instant::now() + PEER_TIMEOUT;
        let status = loop {
            if let Some(status) = client.0.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline, "HTTP client did not exit: {flags:?}");
            thread::sleep(Duration::from_millis(5));
        };
        let mut stdout = String::new();
        client.0.stdout.take().unwrap().read_to_string(&mut stdout).unwrap();
        assert!(status.success(), "{flags:?}: {stdout}");
        assert_eq!(stdout.trim(), "290");
        #[cfg(any(windows, target_os = "linux"))]
        println!("HTTP retained bytes {flags:?}: {} -> {}", checkpoints[0], checkpoints[1]);
    }
}
