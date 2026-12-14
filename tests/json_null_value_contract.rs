use std::sync::Arc;
use xcx::runtime::builtin::date::sql::{format_date, parse_date};
use xcx::runtime::builtin::json::parse::handle_json_parse;
use xcx::runtime::ffi_helpers::json_ffi::xcx_jit_json_get;
use xcx::vm::object::{JsonVal, StringObj};
use xcx::vm::utils::json::{json_val_to_value, value_to_json};
use xcx::vm::value::Value;

#[test]
fn null_identity_order_and_serialization_do_not_depend_on_allocation() {
    let first = json_val_to_value(&JsonVal::Null);
    let second = handle_json_parse("null");
    let flag = Value::from_bool(false);
    assert!(first.is_json());
    assert!(first.is_null());
    assert_eq!(first.type_name(), "null");
    assert_eq!(first, second);
    assert_eq!(first.cmp(&second), std::cmp::Ordering::Equal);
    assert_ne!(first, flag);
    assert!(matches!(value_to_json(&first), JsonVal::Null));
    assert_eq!(first.to_string(), "null");
    assert_eq!(first.to_sql_value(), rusqlite::types::Value::Null);
    assert_eq!(flag.to_sql_value(), rusqlite::types::Value::Integer(0));
    let wrapper = first.as_json();
    assert_eq!(Arc::strong_count(&wrapper), 2);
    unsafe { first.dec_ref(); second.dec_ref(); }
    assert_eq!(Arc::strong_count(&wrapper), 1);
}

#[test]
fn jit_json_materialization_transfers_exactly_one_owned_reference() {
    let root = handle_json_parse(r#"{"empty":null,"text":"hello","list":[1]}"#);
    for field in ["empty", "text", "list"] {
        let path = Value::from_string(Arc::new(StringObj::new(field.as_bytes().to_vec())));
        let mut result = Value::from_bool(false);
        unsafe { xcx_jit_json_get(&mut result, root.bits, root.tag, path.bits, path.tag); }
        if field == "text" {
            let wrapper = result.as_string();
            assert_eq!(Arc::strong_count(&wrapper), 4);
            unsafe { result.dec_ref(); }
            assert_eq!(Arc::strong_count(&wrapper), 3);
        } else {
            let wrapper = result.as_json();
            assert_eq!(Arc::strong_count(&wrapper), 2);
            unsafe { result.dec_ref(); }
            assert_eq!(Arc::strong_count(&wrapper), 1);
        }
        unsafe { path.dec_ref(); }
    }
    unsafe { root.dec_ref(); }
}

#[test]
fn sql_dates_preserve_instants_and_milliseconds_across_supported_formats() {
    for timestamp in [-2208988800123, -1, 0, 1, 1704164645123, 4102444800999] {
        let text = format_date(timestamp);
        assert_eq!(parse_date(&text), Some(timestamp));
        let value = Value::from_date(timestamp);
        assert_eq!(value.to_sql_value(), rusqlite::types::Value::Text(text.clone()));
        let JsonVal::String(json) = value_to_json(&value) else { panic!("date must serialize as a JSON string"); };
        assert_eq!(json.data, text.as_bytes());
    }
    assert_eq!(parse_date("2024-01-02 03:04:05"), Some(1704164645000));
    assert_eq!(parse_date("2024-01-02T03:04:05.123Z"), Some(1704164645123));
    assert_eq!(parse_date("2024-01-02T04:04:05.123+01:00"), Some(1704164645123));
    assert_eq!(parse_date("2024-01-02"), Some(1704153600000));
    for text in ["", "false", "2024-02-30", "2024-01-02 25:00:00"] {
        assert_eq!(parse_date(text), None);
    }
}
