#[path = "network_qualification/http_client.rs"]
mod http_client;
#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;
#[path = "common/artifacts.rs"]
mod artifacts;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

use std::fs::File;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use artifacts::ArtifactDirectory;
use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
use tokio_rustls::TlsAcceptor;
use xcx::vm::core::vm::VM;

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn identity() -> Arc<ServerConfig> {
    let names: Vec<String> = (0..1000).map(|index| format!("node-{index:04}.{}.invalid", "a".repeat(40))).collect();
    let generated = rcgen::generate_simple_self_signed(names).unwrap();
    assert!((50 * 1024..64 * 1024).contains(&generated.cert.der().len()));
    let key = PrivatePkcs8KeyDer::from(generated.signing_key.serialize_der());
    Arc::new(ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![generated.cert.der().clone()], key.into()).unwrap())
}

fn tls_peer(listener: TcpListener, config: Arc<ServerConfig>, count: usize) -> JoinHandle<()> {
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(20), async {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                let mut peers = Vec::new();
                for _ in 0..count {
                    let (stream, _) = listener.accept().await.unwrap();
                    let acceptor = TlsAcceptor::from(Arc::clone(&config));
                    peers.push(tokio::spawn(async move {
                        assert!(acceptor.accept(stream).await.is_err());
                    }));
                }
                for peer in peers { peer.await.unwrap(); }
            }).await.expect("TLS rejection fixture must finish");
        });
    })
}

fn rejected_calls(vm: &Arc<VM>, url: &str) {
    let mut callers = Vec::new();
    for _ in 0..8 {
        let vm = Arc::clone(vm);
        let url = url.to_owned();
        callers.push(thread::spawn(move || http_client::request(&vm, &url, 10_000)));
    }
    for caller in callers {
        assert_eq!(caller.join().unwrap(), (0, Some("HTTP connection failed".to_owned()), 0));
    }
}

fn check_tls_heap(config: &Arc<ServerConfig>) {
    let vm = Arc::new(VM::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}/", listener.local_addr().unwrap());
    let heap = heap_measurement::measure(|| {
        let peer = tls_peer(listener, Arc::clone(config), 8);
        rejected_calls(&vm, &url);
        peer.join().unwrap();
    });
    println!("Concurrent certificate rejection peak_bytes={}, retained_bytes={}", heap.peak_bytes, heap.retained_bytes);
    assert!(heap.peak_bytes < 16 * 1024 * 1024, "{heap:?}");
    assert!(heap.retained_bytes < 4 * 1024 * 1024, "{heap:?}");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}/", listener.local_addr().unwrap());
    let heap = heap_measurement::measure(|| {
        let peer = thread::spawn(move || {
            let mut peers = Vec::new();
            for _ in 0..8 {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
                stream.set_write_timeout(Some(Duration::from_secs(15))).unwrap();
                peers.push(thread::spawn(move || {
                    let mut record = [0; 5];
                    stream.read_exact(&mut record).unwrap();
                    let length = u16::from_be_bytes([record[3], record[4]]) as usize;
                    assert!(length <= 16 * 1024);
                    let mut hello = vec![0; length];
                    stream.read_exact(&mut hello).unwrap();
                    stream.write_all(&[22, 3, 3, 0, 4, 2, 1, 0, 0]).unwrap();
                    let mut buffer = [0; 4096];
                    loop {
                        match stream.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(_) => {}
                            Err(error) if matches!(error.kind(), std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset) => break,
                            Err(error) => panic!("Oversized handshake did not close: {error}"),
                        }
                    }
                }));
            }
            for peer in peers { peer.join().unwrap(); }
        });
        rejected_calls(&vm, &url);
        peer.join().unwrap();
    });
    println!("Oversized TLS handshake peak_bytes={}, retained_bytes={}", heap.peak_bytes, heap.retained_bytes);
    assert!(heap.peak_bytes < 16 * 1024 * 1024, "{heap:?}");
    assert!(heap.retained_bytes < 4 * 1024 * 1024, "{heap:?}");
}

fn check_keylog_environment(config: &Arc<ServerConfig>) {
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let directory = ArtifactDirectory::new("http_tls_keylog");
        let keylog = directory.join("keylog.txt");
        std::fs::write(&keylog, b"preserve fixture content\n").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://localhost:{}/", listener.local_addr().unwrap().port());
        let peer = tls_peer(listener, Arc::clone(config), 1);
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/http_response_size_limit.xcx");
        let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags).arg(fixture)
            .env("XCX_HTTP_LIMIT_TEST_URL", url)
            .env("SSLKEYLOGFILE", &keylog).env("RUST_LOG", "trace")
            .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = process.0.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        };
        peer.join().unwrap();
        let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', "");
        let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert_eq!(stdout, "0\nfalse\nHTTP connection failed\n");
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(std::fs::read(&keylog).unwrap(), b"preserve fixture content\n");
        drop(process);
        directory.complete();
    }
}

#[test]
fn concurrent_tls_failures_are_bounded_and_cli_key_logging_stays_disabled() {
    let config = identity();
    check_tls_heap(&config);
    check_keylog_environment(&config);
}
