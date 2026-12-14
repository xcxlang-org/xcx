#[path = "../mail_preparation/heap_measurement.rs"]
mod heap_measurement;

use cap_std::fs::Dir;
use hickory_resolver::proto::{op::Message, rr::{RData, Record, RecordType, rdata::{A, AAAA}}};
use parking_lot::RwLock;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, UdpSocket};
use tokio_rustls::{TlsAcceptor, rustls::{self, pki_types::PrivatePkcs8KeyDer}};
use crate::mail::contract::{MAIL_FIELD_COUNT, MESSAGE_FIELD_COUNT, MESSAGE_SIZE_LIMIT, SEND_WORKSPACE_LIMIT, MailFieldKind, MessageFieldKind};
use crate::runtime::builtin::mail::{config, delivery::submit_with, files::MailFiles, message::MessageFields, resolver::ResolverSettings, resources::Usage};
use crate::vm::{core::vm::VM, object::{ArrayObj, MailObj, StringObj}, value::Value};
use super::{Confirmation, TlsSettings};

const HOST: &str = "smtp.fixture.example.com";
const CHILD: &str = "XCX_SECURE_MAIL_HEAP_CHILD";
const USER: &str = "XCX_SECURE_MAIL_HEAP_USER";
const PASS: &str = "XCX_SECURE_MAIL_HEAP_PASS";
const WAIT: Duration = Duration::from_secs(15);
const BODY_BYTES: usize = MESSAGE_SIZE_LIMIT - 4096;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

fn string(bytes: impl Into<Vec<u8>>) -> Value {
    Value::from_string(Arc::new(StringObj::new(bytes.into())))
}

fn array(value: Value) -> Value {
    Value::from_array(Arc::new(RwLock::new(ArrayObj::new(vec![value]))))
}

fn mailer(vm: &VM, port: u16) -> Arc<MailObj> {
    use MailFieldKind as Field;
    let mut values = [Value::from_bool(false); MAIL_FIELD_COUNT];
    let mut mask = 0;
    for (field, value) in [
        (Field::Host, string(HOST.as_bytes())),
        (Field::Port, Value::from_i64(i64::from(port))),
        (Field::Tls, string(b"implicit".as_slice())),
        (Field::User, string(USER.as_bytes())),
        (Field::Pass, string(PASS.as_bytes())),
        (Field::From, string(b"sender@example.com".as_slice())),
        (Field::Allow, array(string(b"example.com".as_slice()))),
    ] {
        values[field as usize] = value;
        mask |= field.mask();
    }
    let handle = config::create(1, mask, &values, vm.mail_resources()).unwrap();
    let mailer = handle.as_mail();
    for value in values.into_iter().chain([handle]) { unsafe { value.dec_ref(); } }
    mailer
}

fn tls() -> (TlsAcceptor, TlsSettings) {
    let identity = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let key = PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
    let mut roots = rustls::RootCertStore::empty();
    roots.add(identity.cert.der().clone()).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![identity.cert.der().clone()], key.into()).unwrap();
    (TlsAcceptor::from(Arc::new(config)), TlsSettings::from_roots(roots).unwrap())
}

async fn serve_dns(socket: UdpSocket) {
    let mut buffer = [0; 1232];
    for (kind, answer) in [
        (RecordType::A, RData::A(A(Ipv4Addr::LOCALHOST))),
        (RecordType::AAAA, RData::AAAA(AAAA(Ipv6Addr::LOCALHOST))),
    ] {
        let (length, peer) = socket.recv_from(&mut buffer).await.unwrap();
        let mut request = Message::from_vec(&buffer[..length]).unwrap();
        let query = request.queries.pop().unwrap();
        assert_eq!(query.name().to_ascii(), format!("{HOST}."));
        assert_eq!(query.query_type(), kind);
        let mut response = Message::response(request.metadata.id, request.metadata.op_code);
        response.metadata.recursion_available = true;
        response.add_answer(Record::from_rdata(query.name().clone(), 60, answer));
        response.add_query(query);
        socket.send_to(&response.to_vec().unwrap(), peer).await.unwrap();
    }
}

async fn serve_smtp(listener: TcpListener, acceptor: TlsAcceptor) -> usize {
    let (socket, _) = listener.accept().await.unwrap();
    let stream = acceptor.accept(socket).await.unwrap();
    assert_eq!(stream.get_ref().1.server_name(), Some(HOST));
    let mut wire = BufReader::new(stream);
    wire.get_mut().write_all(b"220 owned relay\r\n").await.unwrap();
    wire.get_mut().flush().await.unwrap();
    let mut line = Vec::with_capacity(1024);
    for (command, reply) in [
        (b"EHLO xcx.local\r\n".as_slice(), b"250-owned relay\r\n250 AUTH PLAIN\r\n".as_slice()),
        (b"AUTH PLAIN AHVzZXIAcGFzcw==\r\n".as_slice(), b"235 authenticated\r\n".as_slice()),
        (b"MAIL FROM:<sender@example.com>\r\n".as_slice(), b"250 sender accepted\r\n".as_slice()),
        (b"RCPT TO:<recipient@example.com>\r\n".as_slice(), b"250 recipient accepted\r\n".as_slice()),
        (b"DATA\r\n".as_slice(), b"354 continue\r\n".as_slice()),
    ] {
        line.clear();
        wire.read_until(b'\n', &mut line).await.unwrap();
        assert_eq!(line, command);
        wire.get_mut().write_all(reply).await.unwrap();
        wire.get_mut().flush().await.unwrap();
    }

    let mut length = 0;
    loop {
        line.clear();
        assert_ne!(wire.read_until(b'\n', &mut line).await.unwrap(), 0);
        if line == b".\r\n" { break; }
        length += line.len();
    }
    wire.get_mut().write_all(b"250 accepted\r\n").await.unwrap();
    wire.get_mut().flush().await.unwrap();
    line.clear();
    wire.read_until(b'\n', &mut line).await.unwrap();
    assert_eq!(line, b"QUIT\r\n");
    wire.get_mut().write_all(b"221 closing\r\n").await.unwrap();
    wire.get_mut().flush().await.unwrap();
    let _ = wire.get_mut().shutdown().await;
    length
}

fn measure_submission() {
    let vm = VM::new();
    let files = MailFiles::new(Dir::open_ambient_dir(".", cap_std::ambient_authority()).unwrap());
    let (acceptor, trust) = tls();
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let dns_endpoint = udp.local_addr().unwrap();
    udp.set_nonblocking(true).unwrap();
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mailer = mailer(&vm, tcp.local_addr().unwrap().port());
    tcp.set_nonblocking(true).unwrap();
    let (ready, started) = std::sync::mpsc::sync_channel(0);
    let server = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let udp = UdpSocket::from_std(udp).unwrap();
            let tcp = TcpListener::from_std(tcp).unwrap();
            ready.send(()).unwrap();
            tokio::time::timeout(WAIT, async {
                let dns = tokio::spawn(serve_dns(udp));
                let length = serve_smtp(tcp, acceptor).await;
                dns.await.unwrap();
                length
            }).await.expect("owned secure submission must finish")
        })
    });
    started.recv_timeout(WAIT).unwrap();

    let mut body = vec![b'a'; BODY_BYTES];
    for line in body.chunks_exact_mut(76) { line[74..].copy_from_slice(b"\r\n"); }
    use MessageFieldKind as Field;
    let mut values = [Value::from_bool(false); MESSAGE_FIELD_COUNT];
    values[Field::To as usize] = array(string(b"recipient@example.com".as_slice()));
    values[Field::Subject as usize] = string(b"Secure submission heap".as_slice());
    values[Field::Text as usize] = string(body);
    let mask = Field::To.mask() | Field::Subject.mask() | Field::Text.mask();
    let fields = MessageFields::new(&values, mask).unwrap();

    let mut mime_bytes = 0;
    let started_at = Instant::now();
    let heap = heap_measurement::measure(|| {
        let result = submit_with(&vm, Arc::clone(&mailer), &fields, &files,
            || ResolverSettings::new(&[dns_endpoint], &[], b"", 1), Some(trust)).unwrap();
        assert_eq!(result, Confirmation { smtp_code: 250, cleanup_failed: false });
        mime_bytes = server.join().unwrap();
        vm.network_runtime().shutdown().unwrap();
    });
    assert!((BODY_BYTES..=MESSAGE_SIZE_LIMIT).contains(&mime_bytes), "{mime_bytes}");
    assert_eq!(vm.mail_resources().usage(), Usage::default());
    for value in values { unsafe { value.dec_ref(); } }
    println!("DNS/TLS SMTP elapsed_ms={} mime_bytes={} heap_peak_bytes={} retained_bytes={}",
        started_at.elapsed().as_millis(), mime_bytes, heap.peak_bytes, heap.retained_bytes);
    assert!(heap.peak_bytes <= SEND_WORKSPACE_LIMIT, "{heap:?}");
    assert!(heap.retained_bytes < 1024 * 1024, "{heap:?}");
}

#[test]
fn secure_dns_submission_keeps_near_limit_mime_within_workspace() {
    if std::env::var_os(CHILD).is_some() {
        measure_submission();
        return;
    }
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::secure_dns_submission_keeps_near_limit_mime_within_workspace");
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test, "--nocapture", "--test-threads=1"])
        .env(CHILD, "1").env(USER, "user").env(PASS, "pass")
        .output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.contains("DNS/TLS SMTP elapsed_ms="),
        "{stdout}{}", String::from_utf8_lossy(&output.stderr));
    print!("{stdout}");
}
