use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use parking_lot::RwLock;
use xcx::jit::type_inference::analyze_chunk_types;
use xcx::vm::core::vm::{ExecutionSession, SharedContext, VM};
use xcx::vm::object::{ArrayObj, BoolArrayObj, JsonObj, JsonVal, MapObj, StringObj};
use xcx::vm::opcode::{Chunk, OpCode, TypeTag};
use xcx::vm::value::Value;

fn return_global<T>(value: Value, object: Arc<T>, disable_jit: bool, view: impl Fn(Value) -> Arc<T>) {
    let vm = Arc::new(VM::new());
    vm.disable_jit.store(disable_jit, Ordering::Release);
    vm.set_global(23, value);
    let context = SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None };
    let chunk = Arc::new(Chunk::new(
        vec![OpCode::GetVar { dst: 0, idx: 23 }, OpCode::Return { src: 0 }],
        vec![Default::default(); 2], false, 1, "return_global".into(), 0,
    ));
    for _ in 0..100 {
        let mut session = ExecutionSession::fork(&vm);
        let returned = session.run(chunk.clone(), context.clone(), &[]).unwrap();
        assert_eq!(returned.tag, value.tag);
        assert_ne!(returned.bits, value.bits);
        assert_eq!(returned.to_string(), value.to_string());
        let copied = view(returned);
        assert_eq!(Arc::strong_count(&copied), 3);
        assert_eq!(Arc::strong_count(&object), 3);
        drop(session);
        assert_eq!(Arc::strong_count(&copied), 2);
        assert_eq!(Arc::strong_count(&object), 3);
        unsafe { returned.dec_ref(); }
        assert_eq!(Arc::strong_count(&copied), 1);
        assert_eq!(Arc::strong_count(&object), 3);
    }
    vm.set_global(23, Value::from_bool(false));
    unsafe { value.dec_ref(); }
    assert_eq!(Arc::strong_count(&object), 1);
}

#[test]
fn global_container_results_remain_owned_after_snapshot_destruction() {
    for disable_jit in [false, true] {
        let json = Arc::new(JsonObj::new(JsonVal::from_serde(serde_json::json!({"value":7}))));
        return_global(Value::from_json(json.clone()), json, disable_jit, |value| value.as_json());
        let array = Arc::new(RwLock::new(ArrayObj::new(vec![Value::from_i64(7)])));
        return_global(Value::from_array(array.clone()), array, disable_jit, |value| value.as_array());
        let map = Arc::new(RwLock::new(MapObj::new(vec![(Value::from_i64(1), Value::from_i64(7))])));
        return_global(Value::from_map(map.clone()), map, disable_jit, |value| value.as_map());
        let array = Arc::new(RwLock::new(BoolArrayObj::new(vec![1, 0])));
        return_global(Value::from_bool_array(array.clone()), array, disable_jit, |value| value.as_bool_array());
    }
}

#[test]
fn unknown_and_boolean_array_parameters_transfer_owned_returns() {
    for disable_jit in [false, true] {
        for ty in [TypeTag::Unknown, TypeTag::BoolArray] {
            let vm = Arc::new(VM::new());
            vm.disable_jit.store(disable_jit, Ordering::Release);
            let array = Arc::new(RwLock::new(BoolArrayObj::new(vec![1, 0])));
            let value = Value::from_bool_array(array.clone());
            let mut chunk = Chunk::new(vec![OpCode::Return { src: 0 }], vec![Default::default()], false, 1, "return_parameter".into(), 1);
            chunk.param_types = vec![ty];
            let context = SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None };
            let mut session = ExecutionSession::fork(&vm);
            let returned = session.run(Arc::new(chunk), context, &[value]).unwrap();
            assert_eq!(Arc::strong_count(&array), 3);
            unsafe { returned.dec_ref(); value.dec_ref(); }
            assert_eq!(Arc::strong_count(&array), 1);
        }
    }
}

#[test]
fn initialized_heap_candidates_are_tracked_without_promoting_unused_registers() {
    let globals = [OpCode::GetVar { dst: 0, idx: 23 }, OpCode::Return { src: 0 }];
    let (_, heap) = analyze_chunk_types(&globals, &[], None, 0, u32::MAX, TypeTag::Unknown, &HashSet::new());
    assert!(heap);
    let integers = [OpCode::LoadConst { dst: 0, idx: 0 }, OpCode::LoadConst { dst: 1, idx: 1 }, OpCode::Add { dst: 2, src1: 0, src2: 1 }, OpCode::Return { src: 2 }];
    let (_, heap) = analyze_chunk_types(&integers, &[Value::from_i64(2), Value::from_i64(3)], None, 0, u32::MAX, TypeTag::Int, &HashSet::new());
    assert!(!heap);
}

#[test]
fn an_unknown_parameter_can_return_an_owned_string() {
    for disable_jit in [false, true] {
        let vm = Arc::new(VM::new());
        vm.disable_jit.store(disable_jit, Ordering::Release);
        let string = Arc::new(StringObj::new(b"parameter".to_vec()));
        let value = Value::from_string(string.clone());
        let chunk = Arc::new(Chunk::new(vec![OpCode::Return { src: 0 }], vec![Default::default()], false, 1, "return_unknown".into(), 1));
        let context = SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None };
        let mut session = ExecutionSession::fork(&vm);
        let returned = session.run(chunk, context, &[value]).unwrap();
        assert_eq!(Arc::strong_count(&string), 3);
        unsafe { returned.dec_ref(); value.dec_ref(); }
        assert_eq!(Arc::strong_count(&string), 1);
    }
}
