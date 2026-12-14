#[path = "network_qualification/http_client.rs"]
mod http_client;
#[path = "network_qualification/http_peer.rs"]
mod http_peer;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use http_peer::HttpPeer;
use xcx::vm::core::vm::VM;

#[derive(Clone, Copy)]
enum PeerFault { SlowHeaders, PartialBody, SlowBody, StalledTls, HeaderCount, HeaderBytes }

fn accept(listener: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
                return stream;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("HTTP fixture accept failed: {error}"),
        }
    }
}

fn read_head(stream: &mut TcpStream) {
    let mut bytes = Vec::new();
    let mut byte = [0];
    while !bytes.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        assert!(bytes.len() <= 8192);
    }
}

fn wait_for_close(stream: &mut TcpStream) -> usize {
    let mut buffer = [0; 4096];
    let mut received = 0;
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => return received,
            Ok(count) => received += count,
            Err(error) if matches!(error.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted) => return received,
            Err(error) => panic!("Canceled client did not close its peer: {error}"),
        }
    }
}

fn check_fault(vm: &VM, fault: PeerFault) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let scheme = if matches!(fault, PeerFault::StalledTls) { "https" } else { "http" };
    let url = format!("{scheme}://{}/", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        let mut stream = accept(&listener);
        match fault {
            PeerFault::StalledTls => assert!(wait_for_close(&mut stream) > 0),
            PeerFault::SlowHeaders => {
                read_head(&mut stream);
                assert_eq!(wait_for_close(&mut stream), 0);
            }
            PeerFault::PartialBody => {
                read_head(&mut stream);
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc").unwrap();
                stream.shutdown(Shutdown::Write).unwrap();
            }
            PeerFault::SlowBody => {
                read_head(&mut stream);
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc").unwrap();
                assert_eq!(wait_for_close(&mut stream), 0);
            }
            PeerFault::HeaderCount | PeerFault::HeaderBytes => {
                read_head(&mut stream);
                let mut response = b"HTTP/1.1 200 OK\r\n".to_vec();
                if matches!(fault, PeerFault::HeaderCount) {
                    for index in 0..101 {
                        response.extend_from_slice(format!("X-Header-{index}: value\r\n").as_bytes());
                    }
                } else {
                    response.extend_from_slice(b"X-Large: ");
                    response.extend(std::iter::repeat_n(b'x', 512 * 1024));
                    response.extend_from_slice(b"\r\n");
                }
                response.extend_from_slice(b"Content-Length: 0\r\n\r\n");
                if let Err(error) = stream.write_all(&response) {
                    assert!(matches!(error.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted));
                }
            }
        }
    });
    let reply = http_client::request(vm, &url, 500);
    worker.join().unwrap();
    let expected = match fault {
        PeerFault::PartialBody => "HTTP response body could not be read",
        PeerFault::HeaderCount | PeerFault::HeaderBytes => "HTTP request failed",
        _ => "HTTP request timed out",
    };
    assert_eq!(reply, (0, Some(expected.to_owned()), 0));
}

fn check_redirect_deadline(vm: &VM) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for _ in 0..2 {
            let mut stream = accept(&listener);
            read_head(&mut stream);
            thread::sleep(Duration::from_millis(350));
            let sent = stream.write_all(b"HTTP/1.1 302 Found\r\nContent-Length: 0\r\nLocation: /next\r\nConnection: close\r\n\r\n");
            if let Err(error) = sent {
                assert!(matches!(error.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted));
            }
        }
    });
    assert_eq!(http_client::request(vm, &url, 650), (0, Some("HTTP request timed out".to_owned()), 0));
    worker.join().unwrap();
}

#[test]
fn deadlines_cover_headers_body_tls_and_redirects_and_release_the_vm() {
    let peer = HttpPeer::new();
    let vm = VM::new();
    assert_eq!(http_client::request(&vm, &peer.url(), 10_000), (200, None, 2));
    assert_eq!(peer.connections(), 1);
    let refused = TcpListener::bind("127.0.0.1:0").unwrap();
    let refused_url = format!("http://{}/", refused.local_addr().unwrap());
    drop(refused);
    let reply = http_client::request(&vm, &refused_url, 1000);
    assert_eq!(reply.0, 0);
    assert!(reply.1.is_some());
    for fault in [PeerFault::SlowHeaders, PeerFault::PartialBody, PeerFault::SlowBody, PeerFault::StalledTls, PeerFault::HeaderCount, PeerFault::HeaderBytes] {
        check_fault(&vm, fault);
    }
    check_redirect_deadline(&vm);
    assert_eq!(http_client::request(&vm, &peer.url(), 10_000), (200, None, 2));
    assert_eq!(peer.requests(), 2);
}
