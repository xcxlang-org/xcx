use std::sync::Arc;

use super::{SHARED_KEY_LIMIT, parse};
use crate::runtime::builtin::net::workspace::HttpBudget;
use crate::vm::object::JsonVal;

fn decode(bytes: &[u8]) -> JsonVal {
    let workspace = HttpBudget::default().workspace();
    parse(bytes, &mut workspace.lease()).unwrap().unwrap()
}

fn field(document: &JsonVal, row: usize, name: &str) -> (Arc<String>, JsonVal) {
    let JsonVal::Array(rows) = document else { panic!("Expected a JSON array") };
    let rows = rows.read();
    let JsonVal::Object(fields) = &rows[row] else { panic!("Expected a JSON object") };
    let fields = fields.read();
    fields.iter().find(|(key, _)| key.as_str() == name).cloned().unwrap()
}

#[test]
fn repeated_keys_share_storage_only_within_their_response() {
    let bytes = br#"[{"id":1},{"\u0069d":2,"id":3}]"#;
    let first = decode(bytes);
    let second = decode(bytes);
    let (first_key, first_value) = field(&first, 0, "id");
    let (repeated_key, repeated_value) = field(&first, 1, "id");
    let (second_key, second_value) = field(&second, 0, "id");
    assert!(Arc::ptr_eq(&first_key, &repeated_key));
    assert!(!Arc::ptr_eq(&first_key, &second_key));
    assert!(matches!(first_value, JsonVal::Int(1)));
    assert!(matches!(repeated_value, JsonVal::Int(3)));
    assert!(matches!(second_value, JsonVal::Int(1)));
    let released_key = Arc::downgrade(&first_key);
    drop((first_key, repeated_key, first));
    assert!(released_key.upgrade().is_none());
}

#[test]
fn saturated_key_dictionary_keeps_existing_shares_and_decodes_new_keys() {
    let mut objects = vec![r#"{"shared":1}"#.to_owned()];
    for index in 0..SHARED_KEY_LIMIT {
        objects.push(format!(r#"{{"field{index}":{index}}}"#));
    }
    objects.push(r#"{"overflow":2,"shared":3,"overflow":4}"#.to_owned());
    objects.push(r#"{"overflow":5}"#.to_owned());
    let document = decode(format!("[{}]", objects.join(",")).as_bytes());
    let (first_shared, _) = field(&document, 0, "shared");
    let (last_shared, shared_value) = field(&document, SHARED_KEY_LIMIT + 1, "shared");
    let (first_overflow, first_value) = field(&document, SHARED_KEY_LIMIT + 1, "overflow");
    let (last_overflow, last_value) = field(&document, SHARED_KEY_LIMIT + 2, "overflow");
    assert!(Arc::ptr_eq(&first_shared, &last_shared));
    assert!(!Arc::ptr_eq(&first_overflow, &last_overflow));
    assert!(matches!(shared_value, JsonVal::Int(3)));
    assert!(matches!(first_value, JsonVal::Int(4)));
    assert!(matches!(last_value, JsonVal::Int(5)));
}
