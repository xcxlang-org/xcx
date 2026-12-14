#[path = "network_qualification/http_peer.rs"]
mod http_peer;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use http_peer::HttpPeer;

#[test]
fn native_http_requests_survive_origin_cache_churn_in_all_execution_modes() {
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let peers = (0..25).map(|_| HttpPeer::new()).collect::<Vec<_>>();
        let urls = peers.iter().map(HttpPeer::url).collect::<Vec<_>>();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/http_origin_cache.xcx");
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags).arg(fixture)
            .env("XCX_HTTP_ORIGINS", urls.join(","))
            .output().unwrap();
        assert!(output.status.success(), "{flags:?}: {}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let lines = stdout.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 100, "{flags:?}: {stdout}");
        for (index, line) in lines.iter().enumerate() {
            assert_eq!(*line, "200", "{flags:?}, round={}, origin={}: {stdout}", index / 25, index % 25);
        }
        assert_eq!(peers.iter().map(HttpPeer::requests).sum::<usize>(), 100);
        let deadline = Instant::now() + Duration::from_secs(10);
        while peers.iter().any(|peer| peer.connections() != 0) {
            assert!(Instant::now() < deadline, "HTTP client left connections open");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
