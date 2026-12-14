use std::path::Path;
use std::process::{Command, Output};
use std::thread;
use std::time::Duration;

fn redirected_request(target: impl FnOnce(u16) -> String, local_target: bool, flags: &[&str]) -> Output {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let location = tiny_http::Header::from_bytes("Location", target(port)).unwrap();
    let peer = thread::spawn(move || {
        let first = server.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        first.respond(tiny_http::Response::empty(302).with_header(location)).unwrap();
        if local_target {
            let final_request = server.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
            assert_eq!(final_request.url(), "/final");
            final_request.respond(tiny_http::Response::from_string("local")).unwrap();
        }
    });
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/http_redirect_destination_policy.xcx");
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .arg(fixture)
        .env("XCX_HTTP_REDIRECT_TEST_URL", format!("http://127.0.0.1:{port}/"))
        .output()
        .unwrap();
    peer.join().unwrap();
    output
}

#[test]
fn redirects_validate_mapped_addresses_and_preserve_localhost() {
    for flags in [&[][..], &["--no-jit"][..]] {
        let local = redirected_request(|port| format!("http://localhost:{port}/final"), true, flags);
        assert!(local.status.success(), "{}", String::from_utf8_lossy(&local.stderr));
        assert_eq!(String::from_utf8_lossy(&local.stdout).trim(), "200");

        for (target, diagnostic) in [
            ("http://[::ffff:192.168.0.0]:0/", "SSRF - Private IP ranges are blocked"),
            ("http://[::ffff:169.254.0.0]:0/", "SSRF - Link-local addresses are forbidden"),
        ] {
            let blocked = redirected_request(|_| target.to_owned(), false, flags);
            assert_eq!(blocked.status.code(), Some(1));
            let stderr = String::from_utf8_lossy(&blocked.stderr);
            assert!(stderr.contains(diagnostic), "{target} {flags:?}: {stderr}");
        }
    }
}
