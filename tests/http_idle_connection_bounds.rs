#[path = "network_qualification/http_client.rs"]
mod http_client;
#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use xcx::vm::core::vm::VM;

struct IdlePeer {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    live: Arc<AtomicUsize>,
    worker: Option<JoinHandle<()>>,
}

impl IdlePeer {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let live = Arc::new(AtomicUsize::new(0));
        let worker = {
            let stopped = Arc::clone(&stopped);
            let live = Arc::clone(&live);
            thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(30);
                let mut connections = Vec::<TcpStream>::new();
                while connections.len() < 8 {
                    if stopped.load(Ordering::Acquire) { return; }
                    let mut stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline);
                            thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                        Err(error) => panic!("HTTP fixture accept failed: {error}"),
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                    stream.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
                    let mut header = Vec::new();
                    let mut byte = [0];
                    while !header.ends_with(b"\r\n\r\n") {
                        stream.read_exact(&mut byte).unwrap();
                        header.push(byte[0]);
                        assert!(header.len() <= 8192);
                    }
                    assert!(header.starts_with(b"GET / HTTP/1.1\r\n"));
                    connections.push(stream);
                    live.store(connections.len(), Ordering::Release);
                }
                for stream in &mut connections {
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
                    stream.set_nonblocking(true).unwrap();
                }
                while !stopped.load(Ordering::Acquire) && !connections.is_empty() {
                    connections.retain(|stream| {
                        match stream.peek(&mut [0]) {
                            Ok(0) => false,
                            Ok(_) => panic!("Unexpected HTTP request after filling the idle pool"),
                            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => true,
                            Err(error) if matches!(error.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted) => false,
                            Err(error) => panic!("HTTP fixture socket inspection failed: {error}"),
                        }
                    });
                    live.store(connections.len(), Ordering::Release);
                    thread::sleep(Duration::from_millis(5));
                }
                drop(connections);
                live.store(0, Ordering::Release);
            })
        };
        Self { address, stopped, live, worker: Some(worker) }
    }
}

impl Drop for IdlePeer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.worker.take().unwrap().join().unwrap();
    }
}

#[test]
fn sixteen_origins_retain_at_most_six_idle_connections_each_and_close_with_the_vm() {
    let vm = Arc::new(VM::new());
    let mut peers = Vec::new();
    let heap = heap_measurement::measure(|| {
        for _ in 0..16 {
            let peer = IdlePeer::new();
            let url = format!("http://{}/", peer.address);
            let mut callers = Vec::new();
            for _ in 0..8 {
                let vm = Arc::clone(&vm);
                let url = url.clone();
                callers.push(thread::spawn(move || http_client::request(&vm, &url, 30_000)));
            }
            for caller in callers { assert_eq!(caller.join().unwrap(), (200, None, 2)); }
            let deadline = Instant::now() + Duration::from_secs(10);
            while peer.live.load(Ordering::Acquire) != 6 {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            peers.push(peer);
        }
    });
    assert_eq!(peers.iter().map(|peer| peer.live.load(Ordering::Acquire)).sum::<usize>(), 96);
    println!("Idle HTTP pool sockets=96, peak_bytes={}, retained_bytes={}", heap.peak_bytes, heap.retained_bytes);
    assert!(heap.retained_bytes < 16 * 1024 * 1024, "{heap:?}");
    drop(vm);
    let deadline = Instant::now() + Duration::from_secs(10);
    while peers.iter().any(|peer| peer.live.load(Ordering::Acquire) != 0) {
        assert!(Instant::now() < deadline, "VM did not release the idle HTTP pool");
        thread::sleep(Duration::from_millis(5));
    }
}
