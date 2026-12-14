use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, Weak, atomic::{AtomicBool, AtomicUsize, Ordering}};
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct LiveConnection(Arc<AtomicUsize>);

impl Drop for LiveConnection {
    fn drop(&mut self) { self.0.fetch_sub(1, Ordering::Release); }
}

pub struct HttpPeer {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    sockets: Arc<Mutex<Vec<Weak<TcpStream>>>>,
    live: Arc<AtomicUsize>,
    requests: Arc<AtomicUsize>,
    worker: Option<JoinHandle<()>>,
}

impl HttpPeer {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let sockets = Arc::new(Mutex::new(Vec::<Weak<TcpStream>>::new()));
        let live = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(AtomicUsize::new(0));
        let worker = {
            let stopped = Arc::clone(&stopped);
            let sockets = Arc::clone(&sockets);
            let live = Arc::clone(&live);
            let requests = Arc::clone(&requests);
            thread::spawn(move || {
                let mut connections = Vec::new();
                while !stopped.load(Ordering::Acquire) {
                    let stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                        Err(error) => panic!("HTTP fixture accept failed: {error}"),
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
                    stream.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
                    stream.set_nodelay(true).unwrap();
                    let stream = Arc::new(stream);
                    {
                        let mut registry = sockets.lock().unwrap();
                        if stopped.load(Ordering::Acquire) { break; }
                        registry.push(Arc::downgrade(&stream));
                    }
                    let requests = Arc::clone(&requests);
                    let live = Arc::clone(&live);
                    live.fetch_add(1, Ordering::Release);
                    connections.push(thread::spawn(move || {
                        let _connection = LiveConnection(live);
                        let mut socket = stream.as_ref();
                        loop {
                            let mut header = Vec::new();
                            let mut byte = [0];
                            while !header.ends_with(b"\r\n\r\n") {
                                match socket.read(&mut byte) {
                                    Ok(1) => header.push(byte[0]),
                                    _ => return,
                                }
                                assert!(header.len() <= 8192);
                            }
                            assert!(header.starts_with(b"GET / HTTP/1.1\r\n"));
                            requests.fetch_add(1, Ordering::Release);
                            if socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").is_err() { return; }
                        }
                    }));
                }
                for connection in connections { connection.join().unwrap(); }
            })
        };
        Self { address, stopped, sockets, live, requests, worker: Some(worker) }
    }

    pub fn url(&self) -> String { format!("http://{}/", self.address) }

    pub fn connections(&self) -> usize { self.live.load(Ordering::Acquire) }

    pub fn requests(&self) -> usize { self.requests.load(Ordering::Acquire) }

    pub fn close_connections(&self) {
        for socket in self.sockets.lock().unwrap().iter().filter_map(Weak::upgrade) {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for HttpPeer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.close_connections();
        self.worker.take().unwrap().join().unwrap();
    }
}
