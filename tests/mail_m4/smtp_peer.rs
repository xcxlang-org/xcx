use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(10);

pub struct Peer(TcpListener);

impl Peer {
    pub fn bind() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    pub fn address(&self) -> SocketAddr { self.0.local_addr().unwrap() }

    pub fn accept(&self) -> Session {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match self.0.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
                    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
                    stream.set_nodelay(true).unwrap();
                    return Session(BufReader::new(stream));
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "XCX did not open the expected SMTP session");
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("SMTP accept failed: {error}"),
            }
        }
    }

    pub fn assert_no_pending_connection(&self) {
        assert_eq!(self.0.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}

pub struct Session(BufReader<TcpStream>);

impl Session {
    pub fn reply(&mut self, reply: &[u8]) {
        self.0.get_mut().write_all(reply).unwrap();
    }

    fn command(&mut self, expected: &str) {
        let mut line = String::new();
        self.0.read_line(&mut line).unwrap();
        assert_eq!(line, expected);
    }

    pub fn read_message(&mut self, mut observe: impl FnMut(&[u8])) -> usize {
        self.reply(b"220 owned peer\r\n");
        self.command("EHLO xcx.local\r\n");
        self.reply(b"250 owned peer\r\n");
        self.command("MAIL FROM:<sender@example.com>\r\n");
        self.reply(b"250 sender accepted\r\n");
        self.command("RCPT TO:<recipient@example.com>\r\n");
        self.reply(b"250 recipient accepted\r\n");
        self.command("DATA\r\n");
        self.reply(b"354 continue\r\n");
        let mut line = Vec::new();
        let mut bytes = 0;
        loop {
            line.clear();
            assert_ne!(self.0.read_until(b'\n', &mut line).unwrap(), 0);
            if line == b".\r\n" { return bytes; }
            bytes += line.len();
            assert!(bytes <= xcx::mail::contract::MESSAGE_SIZE_LIMIT + 1024);
            observe(&line);
        }
    }

    pub fn confirm(&mut self) {
        self.reply(b"250 message accepted\r\n");
        self.command("QUIT\r\n");
    }

    pub fn expect_closed(&mut self) {
        match self.0.read(&mut [0]) {
            Ok(0) => {},
            Err(error) if matches!(error.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted) => {},
            other => panic!("expected the SMTP socket to close: {other:?}"),
        }
    }

    pub fn finish(mut self) {
        self.confirm();
        self.reply(b"221 goodbye\r\n");
        self.expect_closed();
    }
}
