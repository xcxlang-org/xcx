use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

fn run(url: &str, method: &str, flags: &[&str]) -> serde_json::Value {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/http_redirect_matrix.xcx");
    let output = Command::new(env!("CARGO_BIN_EXE_xcx")).args(flags).arg(fixture)
        .env("XCX_REDIRECT_URL", url).env("XCX_REDIRECT_METHOD", method).output().unwrap();
    assert!(output.status.success(), "{flags:?}: {}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn redirect_methods_body_replay_and_credentials_follow_the_transport_contract() {
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        for method in ["GET", "POST", "HEAD"] {
            for status in [301u16, 302, 303, 307, 308] {
                let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
                let address = peer.server_addr().to_ip().unwrap();
                let followed = method != "POST" || status <= 303;
                let location = if status % 2 == 0 {
                    format!("http://fixture:secret@{address}/target")
                } else { "/target".to_owned() };
                let worker = thread::spawn(move || {
                    let mut first = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
                    assert_eq!(first.url(), "/start");
                    assert_eq!(first.method().as_str(), method);
                    for name in ["Authorization", "Cookie", "Proxy-Authorization"] {
                        assert!(first.headers().iter().any(|header| header.field.equiv(name)));
                    }
                    let mut body = String::new();
                    first.as_reader().read_to_string(&mut body).unwrap();
                    assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap(), serde_json::json!({"id":7}));
                    first.respond(tiny_http::Response::from_string("redirect").with_status_code(status)
                        .with_header(tiny_http::Header::from_bytes("Location", location).unwrap())).unwrap();
                    if followed {
                        let mut target = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
                        assert_eq!(target.url(), "/target");
                        assert_eq!(target.method().as_str(), if method == "POST" { "GET" } else { method });
                        for name in ["Authorization", "Cookie", "Proxy-Authorization"] {
                            assert!(!target.headers().iter().any(|header| header.field.equiv(name)));
                        }
                        let mut body = Vec::new();
                        target.as_reader().read_to_end(&mut body).unwrap();
                        assert!(body.is_empty());
                        target.respond(tiny_http::Response::from_string("accepted")).unwrap();
                    }
                    assert!(peer.recv_timeout(Duration::from_millis(50)).unwrap().is_none());
                });
                let reply = run(&format!("http://{address}/start"), method, flags);
                worker.join().unwrap();
                assert_eq!(reply["status"], if followed { 200 } else { status });
                assert_eq!(reply["ok"], followed);
                if method == "HEAD" { assert_eq!(reply["text"], ""); }
                else { assert_eq!(reply["text"], if followed { "accepted" } else { "redirect" }); }
            }
        }
    }
}

#[test]
fn redirect_loops_stop_after_five_followed_hops() {
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = peer.server_addr().to_ip().unwrap();
        let worker = thread::spawn(move || {
            for index in 0..6 {
                let mut request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
                assert_eq!(request.method(), &tiny_http::Method::Get);
                assert_eq!(request.url(), "/start");
                for name in ["Authorization", "Cookie", "Proxy-Authorization"] {
                    assert_eq!(request.headers().iter().any(|header| header.field.equiv(name)), index == 0);
                }
                let mut body = Vec::new();
                request.as_reader().read_to_end(&mut body).unwrap();
                if index > 0 { assert!(body.is_empty()); }
                request.respond(tiny_http::Response::empty(302)
                    .with_header(tiny_http::Header::from_bytes("Location", "/start").unwrap())).unwrap();
            }
            assert!(peer.recv_timeout(Duration::from_millis(50)).unwrap().is_none());
        });
        let reply = run(&format!("http://{address}/start"), "GET", flags);
        worker.join().unwrap();
        assert_eq!(reply["status"], 0);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], "HTTP redirect limit reached");
    }
}
