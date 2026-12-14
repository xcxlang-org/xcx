use std::sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_rustls::{TlsAcceptor, rustls::{self, pki_types::PrivatePkcs8KeyDer}};
use xcx::runtime::builtin::mail::config::SecurityMode;
use xcx::runtime::builtin::mail::transport::{ConnectionTarget, FailureKind, OperationTimeouts, SocketTransport, TlsSettings};

struct Observer {
    tls_events: AtomicUsize,
    application_events: AtomicUsize,
    identities: Mutex<usize>,
}

static OBSERVER: Observer = Observer {
    tls_events: AtomicUsize::new(0),
    application_events: AtomicUsize::new(0),
    identities: Mutex::new(0),
};

impl log::Log for Observer {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool { true }

    fn log(&self, record: &log::Record<'_>) {
        if record.target().starts_with("rustls::") {
            self.tls_events.fetch_add(1, Ordering::Relaxed);
            if record.args().to_string().contains("mail-tls-private.invalid") {
                *self.identities.lock().unwrap() += 1;
            }
        } else if record.target() == "mail_test_application" {
            self.application_events.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn flush(&self) {}
}

#[test]
fn verbose_logging_cannot_observe_mail_tls_or_its_verification_identity() {
    log::set_logger(&OBSERVER).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), async {
            let generated = rcgen::generate_simple_self_signed(vec!["mail-tls-private.invalid".to_owned()]).unwrap();
            let key = PrivatePkcs8KeyDer::from(generated.signing_key.serialize_der());
            let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions().unwrap().with_no_client_auth()
                .with_single_cert(vec![generated.cert.der().clone()], key.into()).unwrap();
            let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let endpoint = listener.local_addr().unwrap();
            let peer = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                TlsAcceptor::from(Arc::new(config)).accept(stream).await.is_err()
            });
            let target = ConnectionTarget::new(endpoint, "mail-tls-private.invalid", SecurityMode::Implicit).unwrap();
            let result = SocketTransport::connect(target, TlsSettings::default_roots().unwrap(), OperationTimeouts::default()).await;
            let error = result.err().expect("an untrusted certificate must fail verification");
            assert_eq!(error.kind, FailureKind::Certificate);
            assert!(peer.await.unwrap());
        }).await.expect("owned local TLS exchange must finish");
    });
    log::info!(target: "mail_test_application", "application logging remains enabled");
    assert_eq!(OBSERVER.application_events.load(Ordering::Relaxed), 1);
    let tls_events = OBSERVER.tls_events.load(Ordering::Relaxed);
    let identity_events = *OBSERVER.identities.lock().unwrap();
    assert_eq!((tls_events, identity_events), (0, 0), "mail TLS must not emit library events or its configured identity");
}
