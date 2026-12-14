#[path = "common/artifacts.rs"]
mod artifacts;
#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;

use artifacts::ArtifactDirectory;
use cap_std::fs::Dir;
use parking_lot::RwLock;
use serial_test::serial;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;
use xcx::mail::contract::{MESSAGE_FIELD_COUNT, MESSAGE_SIZE_LIMIT, SEND_WORKSPACE_LIMIT, MessageFieldKind as Field};
use xcx::runtime::builtin::mail::config::{MailConfig, SecurityMode};
use xcx::runtime::builtin::mail::delivery::{SubmitError, submit};
use xcx::runtime::builtin::mail::error::{Acceptance, DeliveryError};
use xcx::runtime::builtin::mail::files::MailFiles;
use xcx::runtime::builtin::mail::message::MessageFields;
use xcx::runtime::builtin::mail::resources::Usage;
use xcx::runtime::builtin::mail::transport::{Confirmation, Phase};
use xcx::vm::core::vm::VM;
use xcx::vm::object::{ArrayObj, MailObj, StringObj};
use xcx::vm::value::Value;

const WAIT: Duration = Duration::from_secs(10);
type Wire = BufReader<TcpStream>;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

fn peer(run: impl FnOnce(Wire) + Send + 'static) -> (SocketAddr, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let worker = thread::spawn(move || {
        let deadline = std::time::Instant::now() + WAIT;
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(std::time::Instant::now() < deadline, "SMTP client never connected");
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("SMTP accept failed: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.set_write_timeout(Some(WAIT)).unwrap();
        run(BufReader::new(stream));
    });
    (address, worker)
}

fn reply(wire: &mut Wire, reply: &[u8]) { wire.get_mut().write_all(reply).unwrap(); }

fn expect_closed(wire: &mut Wire) {
    match wire.read(&mut [0]) {
        Ok(0) => {}
        Err(error) if error.kind() == ErrorKind::ConnectionReset => {}
        other => panic!("expected the SMTP connection to close without more data: {other:?}"),
    }
}

fn command(wire: &mut Wire, expected: &str) {
    let mut line = String::new();
    wire.read_line(&mut line).unwrap();
    assert_eq!(line, format!("{expected}\r\n"));
}

fn envelope(wire: &mut Wire) {
    reply(wire, b"220 owned SMTP peer\r\n");
    command(wire, "EHLO xcx.local");
    reply(wire, b"250 owned SMTP peer\r\n");
    command(wire, "MAIL FROM:<sender@example.com>");
    reply(wire, b"250 sender accepted\r\n");
    command(wire, "RCPT TO:<recipient@example.com>");
}

fn data(wire: &mut Wire) -> usize {
    envelope(wire);
    reply(wire, b"250 recipient accepted\r\n");
    command(wire, "DATA");
    reply(wire, b"354 continue\r\n");
    let mut line = String::new();
    let mut dot_stuffed = false;
    let mut length = 0;
    loop {
        line.clear();
        assert_ne!(wire.read_line(&mut line).unwrap(), 0);
        if line == ".\r\n" { break; }
        dot_stuffed |= line == "..owned body\r\n";
        length += line.len();
    }
    assert!(dot_stuffed);
    length
}

fn text(bytes: &[u8]) -> Arc<StringObj> { Arc::new(StringObj::new(bytes.to_vec())) }

fn send(vm: &VM, address: SocketAddr) -> Result<Confirmation, SubmitError> {
    send_body(vm, address, text(b".owned body\r\n"))
}

fn send_body(vm: &VM, address: SocketAddr, body: Arc<StringObj>) -> Result<Confirmation, SubmitError> {
    let directory = ArtifactDirectory::new("mail_smtp_transport");
    let files = MailFiles::new(Dir::open_ambient_dir(&directory, cap_std::ambient_authority()).unwrap());
    let config = MailConfig {
        host: text(address.ip().to_string().as_bytes()), port: address.port(),
        security: SecurityMode::PlaintextLoopback, user: None, pass: None,
        from: text(b"sender@example.com"), allow: vec!["example.com".to_owned()],
        rate: 100, retries: 0, dry_run: false,
    };
    let mut values = [Value::from_bool(false); MESSAGE_FIELD_COUNT];
    values[Field::To as usize] = Value::from_array(Arc::new(RwLock::new(ArrayObj::new(vec![
        Value::from_string(text(b"recipient@example.com")),
    ]))));
    values[Field::Subject as usize] = Value::from_string(text(b"SMTP delivery"));
    values[Field::Text as usize] = Value::from_string(body);
    let fields = MessageFields::new(&values, Field::To.mask() | Field::Subject.mask() | Field::Text.mask()).unwrap();
    let result = submit(vm, Arc::new(MailObj { declaration: 1, config }), &fields, &files);
    for value in values { unsafe { value.dec_ref(); } }
    directory.complete();
    result
}

fn delivery_error(result: Result<Confirmation, SubmitError>) -> DeliveryError {
    match result.unwrap_err() {
        SubmitError::Delivery(error) => error,
        error => panic!("expected transport failure, got {error:?}"),
    }
}

#[test]
#[serial]
fn confirmed_data_survives_quit_failure() {
    let vm = VM::new();
    for cleanup_failed in [false, true] {
        let (address, peer) = peer(move |mut wire| {
            data(&mut wire);
            reply(&mut wire, b"250 private queue id\r\n");
            command(&mut wire, "QUIT");
            if !cleanup_failed { reply(&mut wire, b"221 closing\r\n"); }
        });
        assert_eq!(send(&vm, address).unwrap(), Confirmation { smtp_code: 250, cleanup_failed });
        peer.join().unwrap();
        assert_eq!(vm.mail_resources().usage(), Usage::default());
    }
}

#[test]
#[serial]
fn rejection_and_loss_of_final_reply_have_distinct_acceptance() {
    let vm = VM::new();
    for (reply_bytes, smtp_code, eligible) in [
        (b"451 private transient detail\r\n".as_slice(), 451, true),
        (b"552 private permanent detail\r\n".as_slice(), 552, false),
    ] {
        let (address, peer) = peer(move |mut wire| {
            data(&mut wire);
            reply(&mut wire, reply_bytes);
        });
        let error = delivery_error(send(&vm, address));
        assert_eq!((error.runtime_code(), error.phase, error.smtp_code), ("R605", Phase::Data, Some(smtp_code)));
        assert_eq!(error.acceptance(), Acceptance::NotAccepted);
        assert_eq!(error.retry_eligible(), eligible);
        assert!(!error.to_string().contains("private"));
        peer.join().unwrap();
    }
    let (address, peer) = peer(|mut wire| { data(&mut wire); });
    let error = delivery_error(send(&vm, address));
    assert_eq!((error.runtime_code(), error.phase, error.acceptance()), ("R610", Phase::Data, Acceptance::Unknown));
    assert!(!error.retry_eligible());
    assert!(error.to_string().contains("Verify delivery before retrying"));
    peer.join().unwrap();
    assert_eq!(vm.mail_resources().usage(), Usage::default());
}

#[test]
#[serial]
fn rejected_recipient_prevents_data_and_malformed_greeting_aborts() {
    let vm = VM::new();
    let (address, server) = peer(|mut wire| {
        envelope(&mut wire);
        reply(&mut wire, b"550 private recipient detail\r\n");
        expect_closed(&mut wire);
    });
    let error = delivery_error(send(&vm, address));
    assert_eq!((error.runtime_code(), error.phase, error.smtp_code), ("R605", Phase::Envelope, Some(550)));
    server.join().unwrap();
    for greeting in [b"220 truncated".to_vec(), [b"220 ".as_slice(), &vec![b'x'; 2048], b"\r\n"].concat()] {
        let (address, server) = peer(move |mut wire| reply(&mut wire, &greeting));
        let error = delivery_error(send(&vm, address));
        assert_eq!((error.runtime_code(), error.phase, error.acceptance()), ("R609", Phase::Greeting, Acceptance::NotAccepted));
        server.join().unwrap();
    }
    assert_eq!(vm.mail_resources().usage(), Usage::default());
}

#[test]
#[serial]
fn runtime_shutdown_preserves_data_acceptance_and_releases_reservations() {
    for confirmed in [false, true] {
        let vm = Arc::new(VM::new());
        let (at_boundary, reached) = mpsc::sync_channel(0);
        let (address, peer) = peer(move |mut wire| {
            data(&mut wire);
            if confirmed {
                reply(&mut wire, b"250 accepted\r\n");
                command(&mut wire, "QUIT");
            }
            at_boundary.send(()).unwrap();
            expect_closed(&mut wire);
        });
        let caller = Arc::clone(&vm);
        let sending = thread::spawn(move || send(&caller, address));
        reached.recv_timeout(WAIT).unwrap();
        assert!(vm.mail_resources().usage().workspace_bytes > 0);
        vm.network_runtime().shutdown().unwrap();
        let result = sending.join().unwrap();
        if confirmed {
            assert_eq!(result.unwrap(), Confirmation { smtp_code: 250, cleanup_failed: true });
        } else {
            assert_eq!(delivery_error(result).runtime_code(), "R610");
        }
        peer.join().unwrap();
        assert_eq!(vm.mail_resources().usage(), Usage::default());
    }
}

#[test]
#[serial]
fn two_live_sends_hold_slots_and_a_third_is_rejected_without_connecting() {
    let vm = Arc::new(VM::new());
    let (connected, peers) = mpsc::channel();
    let mut workers = Vec::new();
    for _ in 0..2 {
        let connected = connected.clone();
        let (address, server) = peer(move |mut wire| {
            connected.send(()).unwrap();
            expect_closed(&mut wire);
        });
        let caller = Arc::clone(&vm);
        workers.push((thread::spawn(move || send(&caller, address)), server));
    }
    for _ in 0..2 { peers.recv_timeout(WAIT).unwrap(); }
    let unused = TcpListener::bind("127.0.0.1:0").unwrap();
    unused.set_nonblocking(true).unwrap();
    assert_eq!(delivery_error(send(&vm, unused.local_addr().unwrap())).runtime_code(), "R603");
    assert_eq!(unused.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    vm.network_runtime().shutdown().unwrap();
    for (caller, server) in workers {
        assert_eq!(delivery_error(caller.join().unwrap()).runtime_code(), "R609");
        server.join().unwrap();
    }
    assert_eq!(vm.mail_resources().usage(), Usage::default());
}

#[test]
#[serial]
fn near_limit_delivery_stays_within_workspace_and_releases_mime() {
    let vm = VM::new();
    let body_len = MESSAGE_SIZE_LIMIT - 4096;
    let mut bytes = vec![b'a'; body_len];
    let first_line = b".owned body\r\n";
    bytes[..first_line.len()].copy_from_slice(first_line);
    for line in bytes[first_line.len()..].chunks_exact_mut(76) {
        line[74..].copy_from_slice(b"\r\n");
    }
    let body = Arc::new(StringObj::new(bytes));
    let (address, server) = peer(move |mut wire| {
        let length = data(&mut wire);
        assert!((body_len..=MESSAGE_SIZE_LIMIT + 1).contains(&length));
        reply(&mut wire, b"250 accepted\r\n");
        command(&mut wire, "QUIT");
        reply(&mut wire, b"221 closing\r\n");
    });
    let started = std::time::Instant::now();
    let heap = heap_measurement::measure(|| {
        assert_eq!(send_body(&vm, address, Arc::clone(&body)).unwrap(), Confirmation { smtp_code: 250, cleanup_failed: false });
        server.join().unwrap();
        vm.network_runtime().shutdown().unwrap();
    });
    eprintln!("near-limit SMTP elapsed_ms={} heap_peak_bytes={} retained_bytes={}", started.elapsed().as_millis(), heap.peak_bytes, heap.retained_bytes);
    assert!(heap.peak_bytes <= SEND_WORKSPACE_LIMIT, "{heap:?}");
    assert!(heap.retained_bytes < 1024 * 1024, "{heap:?}");
    assert_eq!(vm.mail_resources().usage(), Usage::default());
}
