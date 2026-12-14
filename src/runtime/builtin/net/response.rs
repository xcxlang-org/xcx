use std::sync::Arc;

use parking_lot::RwLock;

use crate::vm::object::{JsonObj, JsonVal, StringObj};

use super::decode;
use super::encode::REPLACEMENT;
use super::transport::HttpFailure;
use super::workspace::{Lease, bytes_for};

pub(super) const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;

pub(super) struct HttpResponse {
    status: u16,
    headers: Vec<(String, Vec<u8>)>,
    body: Vec<u8>,
    lease: Lease,
}

pub(super) async fn read_response(mut response: reqwest::Response, mut lease: Lease) -> Result<HttpResponse, HttpFailure> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| HttpFailure::Request("HTTP response body could not be read"))? {
        let required = body.len() + chunk.len();
        if required > MAX_BODY_BYTES {
            return Err(HttpFailure::BodyLimit);
        }
        lease.grow(&mut body, required, MAX_BODY_BYTES)?;
        body.extend_from_slice(&chunk);
    }
    let mut headers = lease.allocate(response.headers().len())?;
    for (name, _) in response.headers() {
        let Some(value) = response.headers().get(name) else { continue; };
        let Ok(value) = std::str::from_utf8(value.as_bytes()) else { continue; };
        let mut bytes = lease.allocate(value.len())?;
        bytes.extend_from_slice(value.as_bytes());
        let mut name_text = String::new();
        lease.reserve(name.as_str().len())?;
        name_text.try_reserve_exact(name.as_str().len()).map_err(|_| HttpFailure::Capacity)?;
        name_text.push_str(name.as_str());
        headers.push((name_text, bytes));
    }
    Ok(HttpResponse { status: response.status().as_u16(), headers, body, lease })
}

fn normalize_body(body: Vec<u8>, lease: &mut Lease) -> Result<Vec<u8>, HttpFailure> {
    if std::str::from_utf8(&body).is_ok() {
        return Ok(body);
    }
    let mut size = 0;
    for chunk in body.utf8_chunks() {
        size += chunk.valid().len();
        if !chunk.invalid().is_empty() {
            size += REPLACEMENT.len();
        }
        if size > MAX_BODY_BYTES {
            return Err(HttpFailure::BodyLimit);
        }
    }
    let mut text = lease.allocate(size)?;
    for chunk in body.utf8_chunks() {
        text.extend_from_slice(chunk.valid().as_bytes());
        if !chunk.invalid().is_empty() {
            text.extend_from_slice(REPLACEMENT);
        }
    }
    let previous = body.capacity();
    drop(body);
    lease.release(previous);
    Ok(text)
}

fn object(fields: impl IntoIterator<Item = (&'static str, JsonVal)>) -> JsonVal {
    let fields = fields.into_iter().map(|(name, value)| (Arc::new(name.to_owned()), value)).collect();
    JsonVal::Object(Arc::new(RwLock::new(fields)))
}

fn string(bytes: Vec<u8>) -> JsonVal {
    JsonVal::String(Arc::new(StringObj::new(bytes)))
}

pub(super) fn request_failure(message: String) -> JsonVal {
    object([
        ("status", JsonVal::Int(0)),
        ("ok", JsonVal::Bool(false)),
        ("error", string(message.into_bytes())),
        ("text", string(Vec::new())),
    ])
}

pub(super) fn body_limit() -> JsonVal {
    object([
        ("status", JsonVal::Int(413)),
        ("ok", JsonVal::Bool(false)),
        ("error", string(b"Body too large".to_vec())),
    ])
}

pub(super) fn build_response_json(response: HttpResponse) -> Result<JsonVal, HttpFailure> {
    build_response(response, false)
}

pub(super) fn build_binary_response_json(response: HttpResponse) -> Result<JsonVal, HttpFailure> {
    build_response(response, true)
}

fn build_response(response: HttpResponse, binary: bool) -> Result<JsonVal, HttpFailure> {
    let HttpResponse { status, headers, body, mut lease } = response;
    let bytes = if binary { body } else { normalize_body(body, &mut lease)? };
    let mut tree = lease.sibling();
    let decoded = if binary { None } else { decode::parse(&bytes, &mut tree)? };
    let _tree = decoded.as_ref().map(|_| tree);
    lease.reserve_arc::<StringObj>()?;
    let text = string(bytes);
    let body = decoded.unwrap_or_else(|| text.clone());
    let mut fields = lease.allocate(headers.len())?;
    let previous = bytes_for::<(String, Vec<u8>)>(headers.capacity())?;
    for (name, value) in headers {
        lease.reserve_arc::<String>()?;
        lease.reserve_arc::<StringObj>()?;
        fields.push((Arc::new(name), string(value)));
    }
    lease.release(previous);
    lease.reserve_arc::<RwLock<Vec<(Arc<String>, JsonVal)>>>()?;
    lease.reserve_arc::<RwLock<Vec<(Arc<String>, JsonVal)>>>()?;
    lease.reserve_arc::<JsonObj>()?;
    lease.reserve(bytes_for::<(Arc<String>, JsonVal)>(5)? + "statusokbodyheaderstext".len())?;
    for _ in 0..5 { lease.reserve_arc::<String>()?; }
    let fields = [
        ("status", JsonVal::Int(i64::from(status))),
        ("ok", JsonVal::Bool((200..300).contains(&status))),
        ("body", body),
        ("headers", JsonVal::Object(Arc::new(RwLock::new(fields)))),
    ];
    Ok(if binary { object(fields) } else { object(fields.into_iter().chain([("text", text)])) })
}

#[cfg(test)]
#[path = "../../../../tests/network_qualification/http_binary_response.rs"]
mod binary_tests;
