use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
use std::time::Duration;

use rustls::{ClientConfig, RootCertStore, ServerConfig, pki_types::PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use crate::runtime::network::{NetworkProtocol, NetworkRuntime};
use crate::vm::object::JsonVal;

use super::{HttpFailure, HttpTransport};
use super::super::request::{Method, OutboundRequest};
use super::super::response::build_response_json;

struct Observer {
    tls_events: AtomicUsize,
    application_events: AtomicUsize,
}

static OBSERVER: Observer = Observer {
    tls_events: AtomicUsize::new(0),
    application_events: AtomicUsize::new(0),
};

impl log::Log for Observer {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool { true }

    fn log(&self, record: &log::Record<'_>) {
        if record.target().starts_with("rustls::") {
            self.tls_events.fetch_add(1, Ordering::Relaxed);
        } else if record.target() == "http_tls_qualification" {
            self.application_events.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn flush(&self) {}
}

struct Identity {
    server: Arc<ServerConfig>,
    roots: RootCertStore,
}

impl Identity {
    fn new(names: Vec<String>, expired: bool) -> Self {
        let mut parameters = rcgen::CertificateParams::new(names).unwrap();
        if expired {
            parameters.not_before = rcgen::date_time_ymd(2000, 1, 1);
            parameters.not_after = rcgen::date_time_ymd(2001, 1, 1);
        }
        let signing_key = rcgen::KeyPair::generate().unwrap();
        let certificate = parameters.self_signed(&signing_key).unwrap();
        let private_key = PrivatePkcs8KeyDer::from(signing_key.serialize_der());
        let server = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions().unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], private_key.into()).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(certificate.der().clone()).unwrap();
        Self { server: Arc::new(server), roots }
    }
}

async fn check_peer(identity: &Identity, address: IpAddr, host: &str, trusted: bool, accepted: bool) {
    let listener = TcpListener::bind((address, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = Arc::clone(&identity.server);
    let peer = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let Ok(mut stream) = TlsAcceptor::from(server).accept(stream).await else { return false; };
        let mut header = Vec::new();
        let mut byte = [0];
        while !header.ends_with(b"\r\n\r\n") {
            assert!(header.len() < 8192);
            assert_eq!(stream.read(&mut byte).await.unwrap(), 1);
            header.push(byte[0]);
        }
        assert!(header.starts_with(b"GET / HTTP/1.1\r\n"));
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").await.unwrap();
        stream.flush().await.unwrap();
        stream.shutdown().await.unwrap();
        true
    });

    let transport = HttpTransport::default();
    if trusted {
        let tls = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions().unwrap()
            .with_root_certificates(identity.roots.clone())
            .with_no_client_auth();
        assert!(transport.tls.set(tls).is_ok());
    }
    let workspace = transport.workspace();
    let metadata = workspace.lease();
    let request = OutboundRequest {
        method: Method::Get,
        url: format!("https://{host}:{port}/"),
        headers: Vec::new(),
        payload: None,
        timeout: Duration::from_secs(5),
        workspace,
        metadata,
    };
    let result = transport.execute(request).await;
    if accepted {
        let JsonVal::Object(fields) = build_response_json(result.unwrap()).unwrap() else { panic!("HTTP result object"); };
        let fields = fields.read();
        assert!(fields.iter().any(|(key, value)| key.as_str() == "status" && matches!(value, JsonVal::Int(200))));
        assert!(fields.iter().any(|(key, value)| key.as_str() == "text" && matches!(value, JsonVal::String(text) if text.data == b"ok")));
    } else {
        assert!(matches!(result, Err(HttpFailure::Request("HTTP connection failed"))));
    }
    assert_eq!(peer.await.unwrap(), accepted);
}

#[test]
fn production_https_verifies_trust_validity_and_ipv4_ipv6_identities_without_tls_logs() {
    log::set_logger(&OBSERVER).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    NetworkRuntime::default().execute(NetworkProtocol::Http, async {
        tokio::time::timeout(Duration::from_secs(20), async {
            let identity = Identity::new(vec!["localhost".to_owned(), "127.0.0.1".to_owned(), "::1".to_owned()], false);
            let ipv4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
            let ipv6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
            check_peer(&identity, ipv4, "localhost", true, true).await;
            check_peer(&identity, ipv4, "127.0.0.1", true, true).await;
            check_peer(&identity, ipv6, "[::1]", true, true).await;
            check_peer(&identity, ipv4, "localhost", false, false).await;

            let wrong_name = Identity::new(vec!["http-tls-private.invalid".to_owned()], false);
            check_peer(&wrong_name, ipv4, "127.0.0.1", true, false).await;
            let expired = Identity::new(vec!["127.0.0.1".to_owned()], true);
            check_peer(&expired, ipv4, "127.0.0.1", true, false).await;
        }).await.expect("Owned HTTPS qualification must finish");
    }).unwrap();
    log::info!(target: "http_tls_qualification", "Application logging is enabled");
    assert_eq!(OBSERVER.application_events.load(Ordering::Relaxed), 1);
    assert_eq!(OBSERVER.tls_events.load(Ordering::Relaxed), 0);
}
