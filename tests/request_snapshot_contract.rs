use std::sync::Arc;
use std::sync::atomic::Ordering;
use parking_lot::RwLock;
use xcx::vm::{SharedContext, VM, Value};
use xcx::vm::core::vm::ExecutionSession;
use xcx::vm::object::{ArrayObj, JsonObj, JsonVal, StringObj};
use xcx::vm::opcode::{Chunk, OpCode};

fn read(session: &mut ExecutionSession, index: u32) -> Value {
    let bytecode = vec![OpCode::GetVar { dst: 0, idx: index }, OpCode::Return { src: 0 }];
    let chunk = Arc::new(Chunk::new(bytecode, vec![Default::default(); 2], false, 1, "snapshot_read".into(), 0));
    session.run(chunk, SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None }, &[])
        .expect("snapshot value")
}

fn runtime() -> Arc<VM> {
    let vm = Arc::new(VM::new());
    vm.disable_jit.store(true, Ordering::Release);
    vm
}

#[test]
fn mutable_globals_are_isolated_but_aliases_and_ownership_are_preserved() {
    let vm = runtime();
    let text = Arc::new(StringObj::new(b"retained".to_vec()));
    let element = Value::from_string(Arc::clone(&text));
    let source = Arc::new(RwLock::new(ArrayObj::new(vec![element])));
    let original = Value::from_array(Arc::clone(&source));
    vm.set_global(20, original);
    vm.set_global(21, original);
    unsafe { original.dec_ref(); }
    let baseline = Arc::strong_count(&text);
    {
        let mut session = ExecutionSession::fork(&vm);
        let first = read(&mut session, 20);
        let alias = read(&mut session, 21);
        assert_eq!(first.bits, alias.bits);
        assert_ne!(first.bits, Arc::as_ptr(&source) as u64);
        first.as_array().write().elements.push(Value::from_i64(99));
        assert_eq!(alias.as_array().read().elements.len(), 2);
        assert_eq!(source.read().elements.len(), 1);
        unsafe { first.dec_ref(); alias.dec_ref(); }
        let mut independent = ExecutionSession::fork(&vm);
        let second = read(&mut independent, 20);
        assert_eq!(second.as_array().read().elements.len(), 1);
        unsafe { second.dec_ref(); }
    }
    assert_eq!(Arc::strong_count(&text), baseline);
    assert_eq!(Arc::strong_count(&source), 3);
}

#[test]
fn json_child_aliases_are_preserved_without_sharing_mutation_with_the_source() {
    let vm = runtime();
    let child = Arc::new(RwLock::new(vec![JsonVal::Int(7)]));
    let root = JsonVal::Object(Arc::new(RwLock::new(vec![
        (Arc::new("first".into()), JsonVal::Array(Arc::clone(&child))),
        (Arc::new("second".into()), JsonVal::Array(Arc::clone(&child))),
    ])));
    let original = Value::from_json(Arc::new(JsonObj::new(root)));
    vm.set_global(20, original);
    unsafe { original.dec_ref(); }
    {
        let mut session = ExecutionSession::fork(&vm);
        let result = read(&mut session, 20);
        let object = result.as_json();
        let JsonVal::Object(fields) = &object.root else { panic!("object expected") };
        let fields = fields.read();
        let (JsonVal::Array(first), JsonVal::Array(second)) = (&fields[0].1, &fields[1].1) else { panic!("arrays expected") };
        assert!(Arc::ptr_eq(first, second));
        assert!(!Arc::ptr_eq(first, &child));
        first.write().push(JsonVal::Bool(false));
        assert_eq!(second.read().len(), 2);
        assert_eq!(child.read().len(), 1);
        unsafe { result.dec_ref(); }
    }
    assert_eq!(Arc::strong_count(&child), 3);
}
