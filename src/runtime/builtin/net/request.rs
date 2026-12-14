use std::time::Duration;

use crate::vm::object::JsonVal;
use crate::vm::value::Value;

use super::encode::Encoder;
use super::response::MAX_BODY_BYTES;
use super::transport::HttpFailure;
use super::workspace::{Lease, Workspace};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const URL_BYTES_LIMIT: usize = 16 * 1024;
pub(super) const HEADER_LIMIT: usize = 100;
pub(super) const HEADER_BYTES_LIMIT: usize = 64 * 1024;
const URL_TOO_LONG: &str = "HTTP URL too long";
const HEADERS_TOO_LARGE: &str = "HTTP request headers too large";
const REQUEST_BODY_TOO_LARGE: &str = "HTTP request body too large";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Method {
    Get,
    Post,
    Put,
    Delete,
    Patch,
    Head,
}

impl Method {
    fn parse(text: &str) -> Self {
        if text.eq_ignore_ascii_case("POST") { Self::Post }
        else if text.eq_ignore_ascii_case("PUT") { Self::Put }
        else if text.eq_ignore_ascii_case("DELETE") { Self::Delete }
        else if text.eq_ignore_ascii_case("PATCH") { Self::Patch }
        else if text.eq_ignore_ascii_case("HEAD") { Self::Head }
        else { Self::Get }
    }
}

pub(super) struct Payload {
    data: BodyBytes,
    pub json: bool,
}

struct BodyBytes {
    bytes: Vec<u8>,
    _lease: Lease,
}

impl AsRef<[u8]> for BodyBytes {
    fn as_ref(&self) -> &[u8] { &self.bytes }
}

impl Payload {
    fn encode(workspace: &Workspace, json: bool, write: impl FnOnce(&mut Encoder<'_>) -> Result<(), HttpFailure>) -> Result<Self, HttpFailure> {
        let mut lease = workspace.lease();
        let mut encoder = Encoder::new(&mut lease, MAX_BODY_BYTES, REQUEST_BODY_TOO_LARGE);
        write(&mut encoder)?;
        Ok(Self { data: BodyBytes { bytes: encoder.finish(), _lease: lease }, json })
    }

    pub(super) fn into_body(self) -> reqwest::Body {
        bytes::Bytes::from_owner(self.data).into()
    }
}

pub(super) struct OutboundRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub payload: Option<Payload>,
    pub timeout: Duration,
    pub workspace: Workspace,
    pub metadata: Lease,
}

impl OutboundRequest {
    fn new(workspace: Workspace) -> Self {
        let metadata = workspace.lease();
        Self { method: Method::Get, url: String::new(), headers: Vec::new(), payload: None, timeout: DEFAULT_TIMEOUT, workspace, metadata }
    }

    pub(super) fn from_call(workspace: Workspace, method: Value, url: Value, body: Value) -> Result<Self, HttpFailure> {
        let mut request = Self::new(workspace);
        request.set_method(|encoder| encoder.value(method))?;
        request.url = text(&mut request.metadata, URL_BYTES_LIMIT, URL_TOO_LONG, |encoder| encoder.value(url))?;
        if matches!(request.method, Method::Post | Method::Put | Method::Patch) {
            request.payload = Some(Payload::encode(&request.workspace, !body.is_string(), |encoder| {
                if body.is_string() { encoder.push(&body.as_string().data) } else { encoder.value(body) }
            })?);
        }
        Ok(request)
    }

    pub(super) fn supports_options(options: Value) -> bool {
        options.is_map() || options.is_json()
    }

    pub(super) fn from_options(workspace: Workspace, options: Value) -> Result<(Self, bool), HttpFailure> {
        let mut request = Self::new(workspace);
        let mut binary = false;
        if options.is_map() {
            let map = options.as_map();
            let map = map.read_recursive();
            let field = |name: &[u8]| map.iter().find_map(|(key, value)| {
                (key.is_string() && key.as_string().data == name).then_some(*value)
            });
            if let Some(method) = field(b"method") { request.set_method(|encoder| encoder.value(method))?; }
            if let Some(url) = field(b"url") {
                request.url = text(&mut request.metadata, URL_BYTES_LIMIT, URL_TOO_LONG, |encoder| encoder.value(url))?;
            }
            if let Some(timeout) = field(b"timeout").filter(Value::is_int) {
                request.timeout = Duration::from_millis(timeout.as_i64() as u64);
            }
            binary = field(b"binary").is_some_and(|value| value.is_bool() && value.as_bool());
            if let Some(headers) = field(b"headers") {
                request.headers = value_headers(headers, &mut request.metadata)?;
            }
            if let Some(body) = field(b"body") {
                request.payload = Some(Payload::encode(&request.workspace, !body.is_string(), |encoder| encoder.value(body))?);
            }
        } else {
            let options = options.as_json();
            if let JsonVal::Object(fields) = &options.root {
                let fields = fields.read_recursive();
                let field = |name: &str| fields.iter().find_map(|(key, value)| (key.as_str() == name).then_some(value));
                if let Some(method) = field("method") { request.set_method(|encoder| encoder.json_text(method))?; }
                if let Some(url) = field("url") {
                    request.url = text(&mut request.metadata, URL_BYTES_LIMIT, URL_TOO_LONG, |encoder| encoder.json_text(url))?;
                }
                if let Some(JsonVal::Int(timeout)) = field("timeout") {
                    request.timeout = Duration::from_millis(*timeout as u64);
                }
                binary = matches!(field("binary"), Some(JsonVal::Bool(true)));
                if let Some(JsonVal::Object(headers)) = field("headers") {
                    let headers = headers.read_recursive();
                    let mut snapshot = Headers::new(&mut request.metadata, headers.len())?;
                    for (name, value) in headers.iter() {
                        snapshot.push(|encoder| encoder.push(name.as_bytes()), |encoder| match value {
                            JsonVal::String(value) => encoder.push(std::str::from_utf8(&value.data).unwrap_or_default().as_bytes()),
                            other => encoder.json_text(other),
                        })?;
                    }
                    request.headers = snapshot.fields;
                }
                if let Some(body) = field("body") {
                    request.payload = Some(Payload::encode(&request.workspace, !matches!(body, JsonVal::String(_)), |encoder| encoder.json_text(body))?);
                }
            }
        }
        Ok((request, binary))
    }

    fn set_method(&mut self, write: impl FnOnce(&mut Encoder<'_>) -> Result<(), HttpFailure>) -> Result<(), HttpFailure> {
        let mut scratch = self.workspace.lease();
        let method = text(&mut scratch, URL_BYTES_LIMIT, "HTTP method too long", write)?;
        self.method = Method::parse(&method);
        Ok(())
    }
}

struct Headers<'a> {
    lease: &'a mut Lease,
    fields: Vec<(String, String)>,
    remaining: usize,
}

impl<'a> Headers<'a> {
    fn new(lease: &'a mut Lease, count: usize) -> Result<Self, HttpFailure> {
        if count > HEADER_LIMIT { return Err(HttpFailure::Request(HEADERS_TOO_LARGE)); }
        let fields = lease.allocate(count)?;
        Ok(Self { lease, fields, remaining: HEADER_BYTES_LIMIT })
    }

    fn push(&mut self, key: impl FnOnce(&mut Encoder<'_>) -> Result<(), HttpFailure>, value: impl FnOnce(&mut Encoder<'_>) -> Result<(), HttpFailure>) -> Result<(), HttpFailure> {
        let key = text(self.lease, self.remaining, HEADERS_TOO_LARGE, key)?;
        self.remaining -= key.len();
        let value = text(self.lease, self.remaining, HEADERS_TOO_LARGE, value)?;
        self.remaining -= value.len();
        self.fields.push((key, value));
        Ok(())
    }
}

fn text(lease: &mut Lease, limit: usize, limit_error: &'static str, write: impl FnOnce(&mut Encoder<'_>) -> Result<(), HttpFailure>) -> Result<String, HttpFailure> {
    let mut encoder = Encoder::new(lease, limit, limit_error);
    write(&mut encoder)?;
    encoder.finish_text()
}

fn value_headers(headers: Value, lease: &mut Lease) -> Result<Vec<(String, String)>, HttpFailure> {
    if headers.is_map() {
        let headers = headers.as_map();
        let headers = headers.read_recursive();
        let mut snapshot = Headers::new(lease, headers.len())?;
        for (key, value) in headers.iter() {
            snapshot.push(|encoder| encoder.value(*key), |encoder| encoder.value(*value))?;
        }
        return Ok(snapshot.fields);
    }
    if headers.is_array() {
        let headers = headers.as_array();
        let headers = headers.read_recursive();
        let mut snapshot = Headers::new(lease, headers.len())?;
        for pair in headers.iter() {
            let pair = text(snapshot.lease, HEADER_BYTES_LIMIT + 4, HEADERS_TOO_LARGE, |encoder| encoder.value(*pair))?;
            if let Some((key, value)) = pair.split_once(" :: ") {
                snapshot.push(|encoder| encoder.push(key.trim().as_bytes()), |encoder| encoder.push(value.trim().as_bytes()))?;
            }
            let capacity = pair.capacity();
            drop(pair);
            snapshot.lease.release(capacity);
        }
        return Ok(snapshot.fields);
    }
    Ok(Vec::new())
}
