use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::vm::core::vm::{ExecutionSession, SharedContext, VM};
use xcx::vm::object::StringObj;
use xcx::vm::opcode::{Chunk, OpCode};
use xcx::vm::value::Value;

fn assert_owned_return(disable_jit: bool) {
    let vm = Arc::new(VM::new());
    vm.disable_jit.store(disable_jit, Ordering::Release);
    let string = Arc::new(StringObj::new(b"owned global".to_vec()));
    let value = Value::from_string(string.clone());
    vm.set_global(23, value);
    let context = SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None };
    let chunk = Arc::new(Chunk::new(
        vec![OpCode::GetVar { dst: 0, idx: 23 }, OpCode::Return { src: 0 }],
        vec![Default::default(); 2], false, 1, "return_global".into(), 0,
    ));
    let mut session = ExecutionSession::fork(&vm);
    assert_eq!(Arc::strong_count(&string), 4);
    let returned = session.run(chunk, context, &[]).unwrap();
    assert_eq!(returned.bits, value.bits);
    assert_eq!(returned.tag, value.tag);
    assert_eq!(Arc::strong_count(&string), 5, "return must own one reference independently of the snapshot");
    unsafe { returned.dec_ref(); }
    drop(session);
    assert_eq!(Arc::strong_count(&string), 3);
    vm.set_global(23, Value::from_bool(false));
    unsafe { value.dec_ref(); }
    assert_eq!(Arc::strong_count(&string), 1);
}

#[test]
fn jit_returns_an_owned_global_value() {
    assert_owned_return(false);
}

#[test]
fn interpreter_returns_an_owned_global_value() {
    assert_owned_return(true);
}
