use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, rustls::{self, pki_types::PrivatePkcs8KeyDer}};
use super::session::{Confirmation, Credentials, SubmissionProgress, transmit};
use super::{ConnectionTarget, OperationTimeouts, Phase, SecurityMode, TlsSettings};

const HOST: &str = "owned-smtp.invalid";
const WAIT: Duration = Duration::from_secs(5);

fn run(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        tokio::time::timeout(WAIT, future).await.expect("owned SMTP/TLS exchange must finish");
    });
}

fn tls_fixture() -> (TlsAcceptor, TlsSettings) {
    let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let key = PrivatePkcs8KeyDer::from(generated.signing_key.serialize_der());
    let mut roots = rustls::RootCertStore::empty();
    roots.add(generated.cert.der().clone()).unwrap();
    let server = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().unwrap().with_no_client_auth()
        .with_single_cert(vec![generated.cert.der().clone()], key.into()).unwrap();
    (TlsAcceptor::from(Arc::new(server)), TlsSettings::from_roots(roots).unwrap())
}

async fn command(wire: &mut BufReader<impl AsyncRead + Unpin>, expected: &str) {
    let mut command = String::new();
    wire.read_line(&mut command).await.unwrap();
    assert_eq!(command, format!("{expected}\r\n"));
}

async fn reply(wire: &mut BufReader<impl AsyncRead + AsyncWrite + Unpin>, message: &[u8]) {
    wire.get_mut().write_all(message).await.unwrap();
    wire.get_mut().flush().await.unwrap();
}

async fn expect_closed(wire: &mut (impl AsyncRead + Unpin)) {
    match wire.read(&mut [0]).await {
        Ok(0) => {}
        Err(error) if matches!(error.kind(), std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset) => {}
        other => panic!("expected the SMTP connection to close without more data: {other:?}"),
    }
}

async fn upgrade(wire: TcpStream) -> TcpStream {
    let mut wire = BufReader::new(wire);
    reply(&mut wire, b"220 owned peer\r\n").await;
    command(&mut wire, "EHLO xcx.local").await;
    reply(&mut wire, b"250-owned peer\r\n250-AUTH PLAIN\r\n250 STARTTLS\r\n").await;
    command(&mut wire, "STARTTLS").await;
    reply(&mut wire, b"220 begin TLS\r\n").await;
    assert!(wire.buffer().is_empty());
    wire.into_inner()
}

#[test]
fn smtp_auth_follows_verified_tls_and_secure_ehlo() {
    run(async {
        for security in [SecurityMode::Implicit, SecurityMode::StartTls] {
            let (acceptor, settings) = tls_fixture();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let target = ConnectionTarget::new(listener.local_addr().unwrap(), HOST, security).unwrap();
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let stream = if security == SecurityMode::StartTls { upgrade(stream).await } else { stream };
                let stream = acceptor.accept(stream).await.unwrap();
                assert_eq!(stream.get_ref().1.server_name(), Some(HOST));
                let mut wire = BufReader::new(stream);
                if security == SecurityMode::Implicit { reply(&mut wire, b"220 owned peer\r\n").await; }
                command(&mut wire, "EHLO xcx.local").await;
                reply(&mut wire, b"250-owned peer\r\n250 AUTH PLAIN\r\n").await;
                command(&mut wire, "AUTH PLAIN AHVzZXIAcGFzcw==").await;
                reply(&mut wire, b"235 authenticated\r\n").await;
                command(&mut wire, "MAIL FROM:<sender@example.com>").await;
                reply(&mut wire, b"250 sender accepted\r\n").await;
                command(&mut wire, "RCPT TO:<recipient@example.com>").await;
                reply(&mut wire, b"250 recipient accepted\r\n").await;
                command(&mut wire, "DATA").await;
                reply(&mut wire, b"354 continue\r\n").await;
                command(&mut wire, "owned body").await;
                command(&mut wire, ".").await;
                reply(&mut wire, b"250 accepted\r\n").await;
                command(&mut wire, "QUIT").await;
                reply(&mut wire, b"221 closing\r\n").await;
                let _ = wire.get_mut().shutdown().await;
            });
            let loads = Cell::new(0);
            let result = transmit(target, Some(settings), OperationTimeouts::default(), "sender@example.com",
                &["recipient@example.com"], b"owned body\r\n", &SubmissionProgress::default(), || {
                    loads.set(loads.get() + 1);
                    Credentials::new("user".to_owned(), "pass".to_owned()).map(Some)
                }).await.unwrap();
            assert_eq!(loads.get(), 1);
            assert_eq!(result, Confirmation { smtp_code: 250, cleanup_failed: false });
            server.await.unwrap();
        }
    });
}

#[test]
fn authentication_rejections_are_safe_and_classified_by_reply_code() {
    run(async {
        for (reply_bytes, smtp_code, runtime_code, fatal) in [
            (b"454 private temporary auth detail\r\n".as_slice(), 454, "R605", false),
            (b"535 private definitive auth detail\r\n".as_slice(), 535, "R605", false),
        ] {
            let (acceptor, settings) = tls_fixture();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let target = ConnectionTarget::new(listener.local_addr().unwrap(), HOST, SecurityMode::Implicit).unwrap();
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut wire = BufReader::new(acceptor.accept(stream).await.unwrap());
                reply(&mut wire, b"220 owned peer\r\n").await;
                command(&mut wire, "EHLO xcx.local").await;
                reply(&mut wire, b"250-owned peer\r\n250 AUTH PLAIN\r\n").await;
                command(&mut wire, "AUTH PLAIN AHVzZXIAcGFzcw==").await;
                reply(&mut wire, reply_bytes).await;
                expect_closed(&mut wire).await;
            });
            let error = transmit(target, Some(settings), OperationTimeouts::default(), "sender@example.com",
                &["recipient@example.com"], b"owned body\r\n", &SubmissionProgress::default(),
                || Credentials::new("user".to_owned(), "pass".to_owned()).map(Some)).await.unwrap_err();
            assert_eq!((error.runtime_code(), error.phase, error.smtp_code), (runtime_code, Phase::Authentication, Some(smtp_code)));
            assert_eq!(error.is_fatal(), fatal);
            assert_eq!(error.retry_eligible(), (400..500).contains(&smtp_code));
            assert!(!format!("{error:?} {error}").contains("private"));
            server.await.unwrap();
        }
    });
}

#[test]
fn no_credentials_are_read_for_unavailable_starttls_or_unverified_certificates() {
    run(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = ConnectionTarget::new(listener.local_addr().unwrap(), HOST, SecurityMode::StartTls).unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut wire = BufReader::new(stream);
            reply(&mut wire, b"220 owned peer\r\n").await;
            command(&mut wire, "EHLO xcx.local").await;
            reply(&mut wire, b"250-owned peer\r\n250 AUTH PLAIN\r\n").await;
            expect_closed(&mut wire).await;
        });
        let error = transmit(target, None, OperationTimeouts::default(), "sender@example.com",
            &["recipient@example.com"], b"owned body\r\n", &SubmissionProgress::default(),
            || panic!("credential lookup before successful TLS")).await.unwrap_err();
        assert_eq!((error.runtime_code(), error.phase), ("R609", Phase::Handshake));
        server.await.unwrap();

        for trust_certificate in [false, true] {
            let (acceptor, settings) = tls_fixture();
            let host = if trust_certificate { "wrong-host.invalid" } else { HOST };
            let settings = trust_certificate.then_some(settings);
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let target = ConnectionTarget::new(listener.local_addr().unwrap(), host, SecurityMode::StartTls).unwrap();
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                assert!(acceptor.accept(upgrade(stream).await).await.is_err());
            });
            let error = transmit(target, settings, OperationTimeouts::default(), "sender@example.com",
                &["recipient@example.com"], b"owned body\r\n", &SubmissionProgress::default(),
                || panic!("credential lookup before verification")).await.unwrap_err();
            assert_eq!((error.runtime_code(), error.phase), ("R611", Phase::Handshake));
            assert!(error.is_fatal());
            assert!(!format!("{error:?} {error}").contains(host));
            server.await.unwrap();
        }
    });
}

#[test]
fn socket_read_timeout_closes_the_session_with_known_non_acceptance() {
    run(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = ConnectionTarget::new(listener.local_addr().unwrap(), "127.0.0.1", SecurityMode::PlaintextLoopback).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            expect_closed(&mut stream).await;
        });
        let timeouts = OperationTimeouts::new(Duration::from_millis(50)).unwrap();
        let error = transmit(target, None, timeouts, "sender@example.com", &["recipient@example.com"],
            b"owned body\r\n", &SubmissionProgress::default(), || panic!("unexpected credential lookup")).await.unwrap_err();
        assert_eq!((error.runtime_code(), error.phase, error.smtp_code), ("R609", Phase::Greeting, None));
        assert!(!error.retry_eligible());
        server.await.unwrap();
    });
}
