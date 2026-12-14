use std::collections::VecDeque;
use std::error::Error;
use std::io;
use std::net::IpAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Url};
use rustls::{ClientConfig, RootCertStore};

use super::address_policy::{ForbiddenAddress, check_address};
use super::request::{HEADER_BYTES_LIMIT, HEADER_LIMIT, Method, OutboundRequest, URL_BYTES_LIMIT};
use super::resolver::{HttpResolver, ResolveFailure};
use super::response::{HttpResponse, read_response};
use super::workspace::{HttpBudget, Workspace};

const ORIGIN_LIMIT: usize = 16;
const IDLE_PER_ORIGIN: usize = 6;
const REDIRECT_LIMIT: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub(super) enum HttpFailure {
    Address(ForbiddenAddress),
    FileUrl,
    Request(&'static str),
    BodyLimit,
    Capacity,
}

#[derive(Default)]
pub(crate) struct HttpTransport {
    clients: Mutex<VecDeque<(String, Arc<Client>)>>,
    tls: OnceLock<ClientConfig>,
    dns: Arc<HttpResolver>,
    budget: HttpBudget,
}

impl HttpTransport {
    pub(super) fn workspace(&self) -> Workspace {
        self.budget.workspace()
    }

    fn client(&self, url: &Url) -> Result<Arc<Client>, HttpFailure> {
        let origin = url.origin().ascii_serialization();
        let mut clients = self.clients.lock();
        if let Some(index) = clients.iter().position(|(key, _)| key == &origin) {
            let entry = clients.remove(index).expect("existing HTTP client index");
            let client = Arc::clone(&entry.1);
            clients.push_back(entry);
            return Ok(client);
        }
        if clients.len() == ORIGIN_LIMIT {
            let idle = clients.iter().position(|(_, client)| Arc::strong_count(client) == 1)
                .ok_or(HttpFailure::Request("HTTP connection capacity exhausted"))?;
            clients.remove(idle);
        }
        let tls = match self.tls.get() {
            Some(tls) => tls,
            None => {
                let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
                let tls = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                    .with_safe_default_protocol_versions()
                    .map_err(|_| HttpFailure::Request("HTTP TLS initialization failed"))?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                self.tls.get_or_init(|| tls)
            }
        };
        let client = Client::builder()
            .tls_backend_preconfigured(tls.clone())
            .tls_sslkeylogfile(false)
            .no_proxy()
            .http1_only()
            .http1_max_headers(HEADER_LIMIT)
            .gzip(true)
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .retry(reqwest::retry::never())
            .user_agent(concat!("XCX/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT_TIMEOUT)
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(IDLE_PER_ORIGIN)
            .dns_resolver(Arc::clone(&self.dns))
            .build()
            .map_err(|_| HttpFailure::Request("HTTP client initialization failed"))?;
        let client = Arc::new(client);
        clients.push_back((origin, Arc::clone(&client)));
        Ok(client)
    }

    pub(super) async fn execute(&self, request: OutboundRequest) -> Result<HttpResponse, HttpFailure> {
        let deadline = tokio::time::Instant::now().checked_add(request.timeout)
            .ok_or(HttpFailure::Request("Invalid HTTP timeout"))?;
        tokio::time::timeout_at(deadline, self.exchange(request)).await
            .map_err(|_| HttpFailure::Request("HTTP request timed out"))?
    }

    async fn exchange(&self, request: OutboundRequest) -> Result<HttpResponse, HttpFailure> {
        let OutboundRequest { mut method, url: snapshot_url, headers: snapshot_headers, mut payload, workspace, metadata, .. } = request;
        let mut url = parse_url(&snapshot_url)?;
        let mut headers = headers_from(&snapshot_headers)?;
        drop(snapshot_url);
        drop(snapshot_headers);
        drop(metadata);
        for hop in 0..=REDIRECT_LIMIT {
            let client = self.client(&url)?;
            if payload.as_ref().is_some_and(|payload| payload.json) {
                headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
            }
            let mut outgoing = client.request(request_method(method), url.clone()).headers(headers.clone());
            if let Some(payload) = payload.take() {
                outgoing = outgoing.body(payload.into_body());
            }
            let response = outgoing.send().await.map_err(classify_error)?;
            let Some(next_method) = redirect_method(response.status().as_u16(), method) else {
                return read_response(response, workspace.lease()).await;
            };
            let Some(location) = response.headers().get(header::LOCATION) else {
                return read_response(response, workspace.lease()).await;
            };
            if hop == REDIRECT_LIMIT {
                return Err(HttpFailure::Request("HTTP redirect limit reached"));
            }
            let location = location.to_str().map_err(|_| HttpFailure::Request("Invalid HTTP redirect"))?;
            if location.len() > URL_BYTES_LIMIT {
                return Err(HttpFailure::Request("HTTP redirect URL too long"));
            }
            let mut target = url.join(location).map_err(|_| HttpFailure::Request("Invalid HTTP redirect"))?;
            check_url(&target)?;
            target.set_password(None).map_err(|_| HttpFailure::Request("Invalid HTTP redirect"))?;
            target.set_username("").map_err(|_| HttpFailure::Request("Invalid HTTP redirect"))?;
            for name in [header::AUTHORIZATION, header::PROXY_AUTHORIZATION, header::COOKIE, header::HOST,
                header::CONTENT_LENGTH, header::TRANSFER_ENCODING] {
                headers.remove(name);
            }
            url = target;
            method = next_method;
        }
        Err(HttpFailure::Request("HTTP redirect limit reached"))
    }
}

pub(super) fn parse_url(input: &str) -> Result<Url, HttpFailure> {
    if input.len() > URL_BYTES_LIMIT {
        return Err(HttpFailure::Request("HTTP URL too long"));
    }
    let url = Url::parse(input).map_err(|_| HttpFailure::Request("INVALID: Invalid HTTP URL"))?;
    check_url(&url)?;
    Ok(url)
}

fn check_url(url: &Url) -> Result<(), HttpFailure> {
    if url.scheme() == "file" {
        return Err(HttpFailure::FileUrl);
    }
    if !matches!(url.scheme(), "http" | "https") || url.as_str().len() > URL_BYTES_LIMIT {
        return Err(HttpFailure::Request("INVALID: Invalid HTTP URL"));
    }
    let host = url.host_str().ok_or(HttpFailure::Request("INVALID: URL has an empty host"))?;
    if let Ok(address) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        check_address(address).map_err(HttpFailure::Address)?;
    }
    Ok(())
}

fn headers_from(fields: &[(String, String)]) -> Result<HeaderMap, HttpFailure> {
    if fields.len() > HEADER_LIMIT || fields.iter().map(|(name, value)| name.len().saturating_add(value.len())).sum::<usize>() > HEADER_BYTES_LIMIT {
        return Err(HttpFailure::Request("HTTP request headers too large"));
    }
    let mut headers = HeaderMap::with_capacity(fields.len());
    for (name, value) in fields {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| HttpFailure::Request("Invalid HTTP header name"))?;
        let mut value = HeaderValue::from_str(value).map_err(|_| HttpFailure::Request("Invalid HTTP header value"))?;
        if [header::AUTHORIZATION, header::COOKIE, header::PROXY_AUTHORIZATION].contains(&name) {
            value.set_sensitive(true);
        }
        headers.insert(name, value);
    }
    Ok(headers)
}

fn request_method(method: Method) -> reqwest::Method {
    match method {
        Method::Get => reqwest::Method::GET,
        Method::Post => reqwest::Method::POST,
        Method::Put => reqwest::Method::PUT,
        Method::Delete => reqwest::Method::DELETE,
        Method::Patch => reqwest::Method::PATCH,
        Method::Head => reqwest::Method::HEAD,
    }
}

fn redirect_method(status: u16, method: Method) -> Option<Method> {
    match (status, method) {
        (301..=303 | 307 | 308, Method::Get | Method::Head) => Some(method),
        (301..=303, _) => Some(Method::Get),
        _ => None,
    }
}

fn classify_error(error: reqwest::Error) -> HttpFailure {
    let mut cause: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(error) = cause {
        if let Some(reason) = error.downcast_ref::<ForbiddenAddress>() {
            return HttpFailure::Address(*reason);
        }
        if let Some(reason) = error.downcast_ref::<ResolveFailure>() {
            return HttpFailure::Request(reason.0);
        }
        cause = if let Some(error) = error.downcast_ref::<io::Error>() {
            error.get_ref().map(|inner| inner as &(dyn Error + 'static)).or_else(|| error.source())
        } else {
            error.source()
        };
    }
    let message = if error.is_timeout() {
        "HTTP request timed out"
    } else if error.is_connect() {
        "HTTP connection failed"
    } else {
        "HTTP request failed"
    };
    HttpFailure::Request(message)
}

#[cfg(test)]
#[path = "../../../../tests/network_qualification/http_tls_contracts.rs"]
mod tls_contracts;
