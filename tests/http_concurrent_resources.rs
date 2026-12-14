#[path = "network_qualification/http_client.rs"]
mod http_client;
#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use xcx::runtime::network::NetworkProtocol;
use xcx::vm::core::vm::VM;

const TIMEOUT: Duration = Duration::from_secs(60);
const RESPONSE_BYTES: usize = 50 * 1024 * 1024;
const PREFIX_BYTES: usize = 32 * 1024 * 1024;

struct ConcurrentPeer(TcpListener);

impl ConcurrentPeer {
    fn bind() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    fn url(&self) -> String { format!("http://{}/", self.0.local_addr().unwrap()) }

    fn accept(&self, timeout: Duration) -> Option<TcpStream> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.0.accept() {
                Ok((stream, _)) => return Some(stream),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline { return None; }
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("Concurrent HTTP fixture accept failed: {error}"),
            }
        }
    }

    fn request(&self) -> TcpStream {
        let mut stream = self.accept(TIMEOUT).expect("Expected an HTTP connection");
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(TIMEOUT)).unwrap();
        stream.set_nodelay(true).unwrap();
        let mut header = [0; 4096];
        let mut length = 0;
        while !header[..length].ends_with(b"\r\n\r\n") {
            assert!(length < header.len(), "Unexpectedly large fixture request header");
            let count = stream.read(&mut header[length..]).unwrap();
            assert!(count > 0, "Client closed before sending its HTTP request");
            length += count;
        }
        assert!(header[..length].starts_with(b"GET / HTTP/1.1\r\n"));
        stream
    }
}

fn respond(mut stream: TcpStream, mut body: impl Read, length: usize) -> io::Result<()> {
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")?;
    assert_eq!(io::copy(&mut body, &mut stream)?, length as u64);
    Ok(())
}

struct TransferGate(Arc<(Mutex<bool>, Condvar)>);

impl TransferGate {
    fn new() -> Self { Self(Arc::new((Mutex::new(false), Condvar::new()))) }

    fn release(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }
}

impl Drop for TransferGate {
    fn drop(&mut self) { self.release(); }
}

struct GatedBody {
    offset: usize,
    prefix: usize,
    length: usize,
    progress: Option<mpsc::Sender<()>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
}

impl Read for GatedBody {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.offset == self.prefix {
            if let Some(progress) = self.progress.take() {
                progress.send(()).map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
            let (released, _) = self.gate.1.wait_timeout_while(
                self.gate.0.lock().unwrap(), TIMEOUT, |released| !*released,
            ).unwrap();
            if !*released { return Err(io::ErrorKind::TimedOut.into()); }
        }
        let boundary = if self.offset < self.prefix { self.prefix } else { self.length };
        let count = buffer.len().min(boundary - self.offset);
        buffer[..count].fill(b'x');
        self.offset += count;
        Ok(count)
    }
}

fn check_admission_and_mail_isolation() {
    let vm = Arc::new(VM::new());
    let peer = ConcurrentPeer::bind();
    let url = peer.url();
    let mut callers = Vec::new();
    for _ in 0..8 {
        let vm = Arc::clone(&vm);
        let url = url.clone();
        callers.push(thread::spawn(move || http_client::request(&vm, &url, 60_000)));
    }
    let requests = (0..8).map(|_| peer.request()).collect::<Vec<_>>();
    let overflow = http_client::request(&vm, &url, 60_000);
    assert_eq!(overflow, (0, Some("HTTP operation capacity exhausted".to_owned()), 0));
    assert_eq!(vm.network_runtime().execute(NetworkProtocol::Smtp, async { 42 }), Ok(42));
    assert!(peer.accept(Duration::from_millis(50)).is_none());
    for request in requests { respond(request, &b"ok"[..], 2).unwrap(); }
    for caller in callers { assert_eq!(caller.join().unwrap(), (200, None, 2)); }

    let owner = Arc::clone(&vm);
    let recovery = thread::spawn(move || http_client::request(&owner, &url, 60_000));
    respond(peer.request(), &b"ready"[..], 5).unwrap();
    assert_eq!(recovery.join().unwrap(), (200, None, 5));
}

fn check_shared_workspace() {
    let vm = Arc::new(VM::new());
    let peer = ConcurrentPeer::bind();
    let url = peer.url();
    let heap = heap_measurement::measure(|| {
        let gate = TransferGate::new();
        let (finished, replies) = mpsc::channel();
        let mut callers = Vec::new();
        for _ in 0..8 {
            let vm = Arc::clone(&vm);
            let url = url.clone();
            let finished = finished.clone();
            callers.push(thread::spawn(move || finished.send(http_client::request(&vm, &url, 120_000)).unwrap()));
        }
        let requests = (0..8).map(|_| peer.request()).collect::<Vec<_>>();
        let mut transfers = Vec::new();
        for request in requests {
            let body = GatedBody { offset: 0, prefix: PREFIX_BYTES, length: RESPONSE_BYTES, progress: None, gate: Arc::clone(&gate.0) };
            transfers.push(thread::spawn(move || respond(request, body, RESPONSE_BYTES)));
        }
        let first = replies.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(first, (0, Some("HTTP workspace exhausted".to_owned()), 0));
        gate.release();
        let mut successes = 0;
        let mut rejections = 1;
        for _ in 1..8 {
            let reply = replies.recv_timeout(TIMEOUT).unwrap();
            match reply {
                (200, None, RESPONSE_BYTES) => successes += 1,
                (0, Some(error), 0) if error == "HTTP workspace exhausted" => rejections += 1,
                other => panic!("Unexpected HTTP resource result {other:?}"),
            }
        }
        for caller in callers { caller.join().unwrap(); }
        for transfer in transfers {
            if let Err(error) = transfer.join().unwrap() {
                assert!(matches!(error.kind(), io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted));
            }
        }
        assert!(successes > 0);
        assert_eq!(successes + rejections, 8);
        println!("Shared HTTP workspace successes={successes}, capacity_rejections={rejections}");
    });
    println!("Concurrent HTTP heap peak_bytes={}, retained_bytes={}", heap.peak_bytes, heap.retained_bytes);
    assert!(heap.retained_bytes < 16 * 1024 * 1024, "{heap:?}");

    let owner = Arc::clone(&vm);
    let recovery = thread::spawn(move || http_client::request(&owner, &url, 60_000));
    respond(peer.request(), &b"ready"[..], 5).unwrap();
    assert_eq!(recovery.join().unwrap(), (200, None, 5));
}

fn check_shutdown_during_response_bodies() {
    let vm = Arc::new(VM::new());
    let peer = ConcurrentPeer::bind();
    let url = peer.url();
    let mut callers = Vec::new();
    for _ in 0..8 {
        let vm = Arc::clone(&vm);
        let url = url.clone();
        callers.push(thread::spawn(move || http_client::request(&vm, &url, 120_000)));
    }
    let requests = (0..8).map(|_| peer.request()).collect::<Vec<_>>();
    let gate = TransferGate::new();
    let (entered, progress) = mpsc::channel();
    let mut transfers = Vec::new();
    for request in requests {
        let body = GatedBody {
            offset: 0, prefix: 1024 * 1024, length: 2 * 1024 * 1024,
            progress: Some(entered.clone()), gate: Arc::clone(&gate.0),
        };
        transfers.push(thread::spawn(move || respond(request, body, 2 * 1024 * 1024)));
    }
    for _ in 0..8 { progress.recv_timeout(TIMEOUT).unwrap(); }
    assert_eq!(vm.network_runtime().shutdown(), Ok(()));
    for caller in callers {
        assert_eq!(caller.join().unwrap(), (0, Some("HTTP operation was interrupted".to_owned()), 0));
    }
    gate.release();
    for transfer in transfers {
        if let Err(error) = transfer.join().unwrap() {
            assert!(matches!(error.kind(), io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted));
        }
    }
    assert!(!vm.network_runtime().is_running());
    assert_eq!(http_client::request(&vm, &url, 5000), (0, Some("HTTP operation was interrupted".to_owned()), 0));
}

#[test]
fn http_admission_and_shared_workspace_recover_without_consuming_mail_capacity() {
    check_admission_and_mail_isolation();
    check_shared_workspace();
    check_shutdown_during_response_bodies();
}
