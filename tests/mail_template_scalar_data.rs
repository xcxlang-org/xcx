use std::path::PathBuf;
use std::sync::Arc;
use xcx::mail::contract::TemplateOperation;
use xcx::runtime::builtin::mail::evaluate;
use xcx::runtime::builtin::mail::resources::MailResources;
use xcx::vm::object::{JsonObj, JsonVal, StringObj};
use xcx::vm::value::Value;

pub mod common;

#[test]
fn scalar_json_data_renders_in_all_execution_modes_and_hot_functions() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail/template_scalar_data.xcx");
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let result = common::run_file(&fixture, flags);
        assert_eq!(result.code, Some(0), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(result.stdout.replace('\r', ""), "number\nboolean\ntext\nnull\nconstant\n", "{flags:?}");
        assert!(result.stderr.is_empty(), "{flags:?}: {}", result.stderr);
    }
}

#[test]
fn runtime_preserves_both_scalar_and_wrapped_json_representations() {
    let resources = MailResources::default();
    let source = Value::from_string(Arc::new(StringObj::new(b"constant".to_vec())));
    let values = [
        Value::from_i64(42), Value::from_f64(2.5), Value::from_bool(true),
        Value::from_string(Arc::new(StringObj::new(b"text".to_vec()))),
        Value::from_json(Arc::new(JsonObj::new(JsonVal::Null))),
        Value::from_json(Arc::new(JsonObj::new(JsonVal::Int(42)))),
    ];
    for value in values {
        for operation in [TemplateOperation::Render, TemplateOperation::RenderText] {
            let result = evaluate(operation, source, value, &resources).unwrap();
            assert_eq!(result.as_string().data, b"constant");
            unsafe { result.dec_ref(); }
            assert_eq!(resources.usage().workspace_bytes, 0);
        }
        unsafe { value.dec_ref(); }
    }
    unsafe { source.dec_ref(); }
}
