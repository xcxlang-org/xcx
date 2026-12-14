use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

#[test]
fn http_status_json_scalars_text_and_result_fields_match_in_every_execution_mode() {
    let cases: &[(u16, &[u8])] = &[
        (200, br#"{"z":1,"a":[null,true,1.5],"z":2,"text":"a\u0062"}"#),
        (201, b"null"),
        (202, b"false"),
        (200, b"18446744073709551615"),
        (204, b""),
        (302, b"redirect without a location"),
        (404, b"not json"),
        (500, b"{incomplete"),
        (200, &[b'x', 0xff, b'y']),
    ];
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = peer.server_addr().to_ip().unwrap();
        let worker = thread::spawn(move || {
            for (index, &(status, body)) in cases.iter().enumerate() {
                let request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
                assert_eq!(request.url(), format!("/{index}"));
                let response = tiny_http::Response::from_data(body)
                    .with_status_code(status)
                    .with_header(tiny_http::Header::from_bytes("X-Repeat", "first").unwrap())
                    .with_header(tiny_http::Header::from_bytes("X-Repeat", "second").unwrap());
                request.respond(response).unwrap();
            }
        });
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/runtime/http_result_shapes.xcx");
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags)
            .arg(fixture)
            .env("XCX_HTTP_SHAPES_URL", format!("http://{address}"))
            .output()
            .unwrap();
        worker.join().unwrap();
        assert!(output.status.success(), "{flags:?}: {}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let replies = stdout.lines().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()).collect::<Vec<_>>();
        assert_eq!(replies.len(), cases.len());
        for (reply, &(status, bytes)) in replies.iter().zip(cases) {
            let text = String::from_utf8_lossy(bytes);
            let mut expected = serde_json::from_str::<serde_json::Value>(&text)
                .unwrap_or_else(|_| serde_json::Value::String(text.to_string()));
            if status == 200 && bytes == b"18446744073709551615" {
                expected = serde_json::json!(u64::MAX as f64);
            }
            assert_eq!(reply["status"], status);
            assert_eq!(reply["ok"], (200..300).contains(&status));
            assert_eq!(reply["body"], expected);
            assert_eq!(reply["text"], text.as_ref());
            assert_eq!(reply["headers"]["x-repeat"], "first");
            assert_eq!(reply.as_object().unwrap().len(), 5);
            assert!(reply.get("error").is_none());
        }
    }
}
