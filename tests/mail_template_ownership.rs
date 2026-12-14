use std::sync::Arc;
use xcx::mail::contract::{TemplateOperation, WORKSPACE_LIMIT};
use xcx::runtime::ffi_helpers::mail_ffi::xcx_jit_mail_template;
use xcx::vm::core::executor::Executor;
use xcx::vm::core::vm::{SharedContext, VM};
use xcx::vm::object::{JsonObj, JsonVal, StringObj};
use xcx::vm::value::Value;

fn executor(vm: &Arc<VM>) -> Executor {
    Executor::new(vm.clone(), Arc::new(SharedContext {
        constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None,
    }))
}

#[test]
fn ffi_transfers_one_owned_result_and_does_not_retain_template_or_json() {
    let vm = Arc::new(VM::new());
    let mut executor = executor(&vm);
    let source = Arc::new(StringObj::new(b"{{name}}".to_vec()));
    let json = Arc::new(JsonObj::new(JsonVal::from_serde(serde_json::json!({"name":"<Alice>"}))));
    let source_value = Value::from_string(source.clone());
    let json_value = Value::from_json(json.clone());
    for operation in [TemplateOperation::Escape, TemplateOperation::Render, TemplateOperation::RenderText] {
        for _ in 0..1000 {
            let mut result = Value::from_bool(false);
            unsafe {
                xcx_jit_mail_template(&mut result, source_value.bits, source_value.tag, json_value.bits, json_value.tag, operation as u64, &mut executor);
            }
            assert!(result.is_string());
            let owned = result.as_string();
            assert_eq!(Arc::strong_count(&owned), 2);
            assert_eq!(owned.data, match operation {
                TemplateOperation::Escape => b"{{name}}".as_slice(),
                TemplateOperation::Render => b"&lt;Alice&gt;".as_slice(),
                TemplateOperation::RenderText => b"<Alice>".as_slice(),
            });
            unsafe { result.dec_ref(); }
            assert_eq!(Arc::strong_count(&owned), 1);
            assert_eq!(Arc::strong_count(&source), 2);
            assert_eq!(Arc::strong_count(&json), 2);
            assert_eq!(vm.mail_resources().usage().workspace_bytes, 0);
        }
    }
    assert!(executor.halt_state.is_none());
    unsafe { source_value.dec_ref(); json_value.dec_ref(); }
    assert_eq!(Arc::strong_count(&source), 1);
    assert_eq!(Arc::strong_count(&json), 1);
}

#[test]
fn ffi_capacity_failure_sets_recoverable_halt_without_retaining_inputs() {
    let vm = Arc::new(VM::new());
    let mut executor = executor(&vm);
    let source = Arc::new(StringObj::new(b"private body".to_vec()));
    let source_value = Value::from_string(source.clone());
    let mut occupied = vm.mail_resources().workspace();
    occupied.reserve(WORKSPACE_LIMIT).unwrap();
    let mut result = Value::from_bool(false);
    unsafe {
        xcx_jit_mail_template(&mut result, source_value.bits, source_value.tag, 0, 0, TemplateOperation::Escape as u64, &mut executor);
    }
    assert!(result.is_bool_false());
    assert_eq!(executor.halt_pending, xcx::vm::opcode::HALT_LEVEL_ERROR as i64);
    let (level, message) = executor.halt_state.as_ref().unwrap();
    assert_eq!(*level, xcx::vm::opcode::HALT_LEVEL_ERROR);
    assert!(message.starts_with("R603:"));
    assert!(!message.contains("private body"));
    assert_eq!(vm.mail_resources().usage().workspace_bytes, WORKSPACE_LIMIT);
    assert_eq!(Arc::strong_count(&source), 2);
    drop(occupied);
    unsafe { source_value.dec_ref(); }
    assert_eq!(Arc::strong_count(&source), 1);
}
