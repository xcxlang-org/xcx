use std::path::Path;
use std::net::TcpListener;
use std::process::Command;
use std::thread;
use std::time::Duration;

const GZIP_HELLO: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\x03\xcb\x48\xcd\xc9\xc9\x07\x00\x86\xa6\x10\x36\x05\x00\x00\x00";

#[test]
fn http_methods_json_binary_compression_and_invalid_inputs_match_in_all_modes() {
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = peer.server_addr().to_ip().unwrap();
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let proxy_url = format!("http://{}", proxy.local_addr().unwrap());
        let worker = thread::spawn(move || {
            for method in ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD"] {
                let mut request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
                assert_eq!(request.method().as_str(), method);
                assert_eq!(request.url(), "/method");
                let wire_header = request.headers().iter().find(|header| header.field.equiv("X-Wire")).unwrap();
                assert_eq!(wire_header.value.as_str(), method);
                let mut bytes = Vec::new();
                request.as_reader().read_to_end(&mut bytes).unwrap();
                assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(), serde_json::json!({"text":"a\tb","unicode":"é"}));
                request.respond(tiny_http::Response::from_string(serde_json::json!({"method":method}).to_string())).unwrap();
            }
            let mut request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
            assert_eq!(request.method(), &tiny_http::Method::Post);
            assert_eq!(request.url(), "/binary");
            let mut bytes = Vec::new();
            request.as_reader().read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, [0, 0x89, 0, 0xff]);
            request.respond(tiny_http::Response::from_string("binary accepted")).unwrap();
            for (path, bytes) in [("/gzip", GZIP_HELLO), ("/broken-gzip", b"broken gzip".as_slice())] {
                let request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
                assert_eq!(request.url(), path);
                request.respond(tiny_http::Response::from_data(bytes)
                    .with_header(tiny_http::Header::from_bytes("Content-Encoding", "gzip").unwrap())).unwrap();
            }
            assert!(peer.recv_timeout(Duration::from_millis(100)).unwrap().is_none());
        });
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/http_wire_contracts.xcx");
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags).arg(fixture)
            .env("XCX_HTTP_WIRE_URL", format!("http://{address}"))
            .env("HTTP_PROXY", &proxy_url).env("http_proxy", &proxy_url)
            .env("HTTPS_PROXY", &proxy_url).env("https_proxy", &proxy_url)
            .env("ALL_PROXY", &proxy_url).env("all_proxy", &proxy_url)
            .env("NO_PROXY", "").env("no_proxy", "")
            .output().unwrap();
        worker.join().unwrap();
        assert_eq!(proxy.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        assert!(output.status.success(), "{flags:?}: {}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let replies = stdout.lines().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()).collect::<Vec<_>>();
        assert_eq!(replies.len(), 11, "{stdout}");
        for (index, method) in ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD"].iter().enumerate() {
            assert_eq!(replies[index]["status"], 200);
            assert_eq!(replies[index]["ok"], true);
            if *method == "HEAD" {
                assert_eq!(replies[index]["body"], "");
                assert_eq!(replies[index]["text"], "");
            } else {
                assert_eq!(replies[index]["body"], serde_json::json!({"method":method}));
            }
        }
        assert_eq!(replies[6]["body"], "binary accepted");
        assert_eq!(replies[7]["body"], "hello");
        assert_eq!(replies[7]["text"], "hello");
        assert_eq!(replies[8]["status"], 0);
        assert_eq!(replies[8]["error"], "HTTP response body could not be read");
        for reply in &replies[9..] {
            assert_eq!(reply["status"], 0);
            assert_eq!(reply["ok"], false);
            assert!(reply["error"].is_string());
        }
    }
}
