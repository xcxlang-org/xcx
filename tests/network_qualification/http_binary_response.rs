use super::super::workspace::HttpBudget;
use super::{HttpResponse, build_binary_response_json, build_response_json};
use crate::vm::object::JsonVal;

fn response(body: &[u8]) -> HttpResponse {
    let mut lease = HttpBudget::default().workspace().lease();
    let mut bytes = lease.allocate(body.len()).unwrap();
    bytes.extend_from_slice(body);
    HttpResponse { status: 200, headers: Vec::new(), body: bytes, lease }
}

#[test]
fn binary_responses_preserve_bytes_and_skip_json_decoding() {
    let binary: Vec<u8> = (0..=255).collect();
    for payload in [&binary[..], br#"{"data":17}"#] {
        let result = build_binary_response_json(response(payload)).unwrap();
        let JsonVal::Object(fields) = result else { panic!("Expected response object") };
        let fields = fields.read();
        assert!(!fields.iter().any(|(name, _)| name.as_str() == "text"));
        let (_, body) = fields.iter().find(|(name, _)| name.as_str() == "body").unwrap();
        let JsonVal::String(bytes) = body else { panic!("Expected raw string body") };
        assert_eq!(bytes.data.as_slice(), payload);
    }
}

#[test]
fn text_responses_still_normalize_invalid_utf8() {
    let result = build_response_json(response(b"\0\xff")).unwrap();
    let JsonVal::Object(fields) = result else { panic!("Expected response object") };
    let fields = fields.read();
    for key in ["body", "text"] {
        let (_, value) = fields.iter().find(|(name, _)| name.as_str() == key).unwrap();
        let JsonVal::String(bytes) = value else { panic!("Expected text response field") };
        assert_eq!(bytes.data.as_slice(), b"\0\xef\xbf\xbd");
    }
}
