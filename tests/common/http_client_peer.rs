use std::io;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub struct Observation {
    pub method: String,
    pub path: String,
    pub headers: serde_json::Map<String, serde_json::Value>,
    pub body: Vec<u8>,
}

pub struct HttpClientPeer {
    pub base: String,
    pub disconnected: String,
    pub disconnected_localhost: String,
    stop: Arc<AtomicBool>,
    observations: Arc<Mutex<Vec<Observation>>>,
    threads: Vec<JoinHandle<()>>,
}

impl HttpClientPeer {
    pub fn start() -> Self {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
        let base = format!("http://{}", server.server_addr().to_ip().unwrap());
        let disconnect = TcpListener::bind("127.0.0.1:0").unwrap();
        let disconnected = format!("http://{}", disconnect.local_addr().unwrap());
        let disconnected_localhost = format!("http://localhost:{}", disconnect.local_addr().unwrap().port());
        disconnect.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let observations = Arc::new(Mutex::new(Vec::new()));
        let mut threads = Vec::new();
        for _ in 0..2 {
            let server = server.clone();
            let stopped = stop.clone();
            let recorded = observations.clone();
            let origin = base.clone();
            threads.push(thread::spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    if let Some(request) = server.recv_timeout(Duration::from_millis(50)).unwrap() {
                        respond(request, &origin, &recorded);
                    }
                }
            }));
        }
        let stopped = stop.clone();
        threads.push(thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                match disconnect.accept() {
                    Ok((stream, _)) => drop(stream),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
                    Err(error) => panic!("disconnect peer accept: {error}"),
                }
            }
        }));
        Self { base, disconnected, disconnected_localhost, stop, observations, threads }
    }

    pub fn assert_received_requests(&self) {
        let observations = self.observations.lock().unwrap();
        for (method, path, count) in [
            ("POST", "/post", 4), ("PUT", "/put", 2), ("DELETE", "/delete", 2),
            ("PATCH", "/patch", 1), ("HEAD", "/get", 1),
            ("GET", "/delay/1", 1), ("GET", "/redirect/1", 1), ("GET", "/relative-redirect/1", 1),
        ] {
            assert_eq!(observations.iter().filter(|request| request.method == method && request.path == path).count(), count, "{method} {path}");
        }
        let headers = observations.iter().find(|request| request.path == "/headers").unwrap();
        assert_eq!(headers.headers["X-Test-Header"], "XCX-Value");
        assert_eq!(headers.headers["User-Agent"], "XCX-Bot");
        for status in [201, 204, 400, 401, 403, 404, 500] {
            assert_eq!(observations.iter().filter(|request| request.path == format!("/status/{status}")).count(), 1);
        }
        let payloads = observations.iter().filter(|request| request.method == "POST")
            .map(|request| serde_json::from_slice::<serde_json::Value>(&request.body).unwrap()).collect::<Vec<_>>();
        assert!(payloads.iter().any(|body| *body == serde_json::json!({"id": 1})));
        assert!(payloads.iter().any(|body| *body == serde_json::json!({"key": "val"})));
        assert!(payloads.iter().any(|body| body.get("data").and_then(serde_json::Value::as_str).is_some_and(|data| data == "A".repeat(1001))));
        assert!(payloads.iter().any(|body| *body == serde_json::json!({"array": [1, 2, 3], "nested": {"key": "value", "flag": true}, "null": null})));
    }
}

impl Drop for HttpClientPeer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for thread in self.threads.drain(..) {
            let result = thread.join();
            if !std::thread::panicking() { result.unwrap(); }
        }
    }
}

fn canonical_header_name(name: &str) -> String {
    name.split('-').map(|part| {
        let mut letters = part.chars();
        letters.next().map(|first| first.to_ascii_uppercase().to_string() + &letters.as_str().to_ascii_lowercase())
            .unwrap_or_default()
    }).collect::<Vec<_>>().join("-")
}

fn respond(mut request: tiny_http::Request, base: &str, observations: &Mutex<Vec<Observation>>) {
    let method = request.method().as_str().to_owned();
    let path = request.url().to_owned();
    let headers = request.headers().iter().map(|header| {
        (canonical_header_name(&header.field.to_string()), serde_json::Value::String(header.value.to_string()))
    }).collect::<serde_json::Map<_, _>>();
    let mut body = Vec::new();
    request.as_reader().read_to_end(&mut body).unwrap();
    let parsed = if body.is_empty() { serde_json::Value::Null } else { serde_json::from_slice(&body).unwrap() };
    let echo = serde_json::json!({"method": method, "path": path, "headers": headers, "json": parsed});
    observations.lock().unwrap().push(Observation { method, path: path.clone(), headers, body });
    let status = path.strip_prefix("/status/").map(|status| status.parse::<u16>().unwrap()).unwrap_or(200);
    let mut response = tiny_http::Response::from_string(echo.to_string()).with_status_code(status)
        .with_header(tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap());
    if path == "/redirect/1" || path == "/relative-redirect/1" {
        let location = if path == "/redirect/1" { format!("{base}/get") } else { "/get".to_owned() };
        response = response.with_status_code(302)
            .with_header(tiny_http::Header::from_bytes("Location", location).unwrap());
    }
    if path == "/delay/1" { thread::sleep(Duration::from_secs(1)); }
    if let Err(error) = request.respond(response) {
        assert!(path == "/delay/1" && matches!(error.kind(), io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted), "{path}: {error}");
    }
}
