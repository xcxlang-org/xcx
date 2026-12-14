use std::path::Path;
use std::process::{Command, Output};
use std::thread;
use std::time::Duration;

fn redirect_to(location: &str, expected_follow: bool, flags: &[&str]) -> Output {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    let location = tiny_http::Header::from_bytes("Location", location).unwrap();
    let peer = thread::spawn(move || {
        let request = server.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        for name in ["Authorization", "Cookie"] {
            assert!(request.headers().iter().any(|header| header.field.equiv(name)));
        }
        request.respond(tiny_http::Response::empty(302).with_header(location)).unwrap();
        if expected_follow {
            let redirected = server.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
            assert_eq!(redirected.url(), "/result");
            for name in ["Authorization", "Cookie"] {
                assert!(!redirected.headers().iter().any(|header| header.field.equiv(name)));
            }
            redirected.respond(tiny_http::Response::empty(204)).unwrap();
        }
    });
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/http_redirect_transport_contract.xcx");
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .arg(fixture)
        .env("XCX_HTTP_REDIRECT_TRANSPORT_URL", format!("http://{address}/"))
        .output()
        .unwrap();
    peer.join().unwrap();
    output
}

#[test]
fn redirects_drop_credentials_and_reject_file_targets() {
    for flags in [&[][..], &["--no-jit"][..]] {
        let followed = redirect_to("/result", true, flags);
        assert!(followed.status.success(), "{}", String::from_utf8_lossy(&followed.stderr));
        assert_eq!(String::from_utf8_lossy(&followed.stdout).trim(), "204");

        let rejected = redirect_to("file:///unused-redirect-target", false, flags);
        let diagnostic = String::from_utf8_lossy(&rejected.stderr);
        assert_eq!(rejected.status.code(), Some(1), "{diagnostic}");
        assert!(diagnostic.contains("SSRF - file:// URLs are forbidden"), "{diagnostic}");
    }
}
