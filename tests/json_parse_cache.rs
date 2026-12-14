use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::vm::core::vm::{RequestExecutionScope, take_request_fatal};
use xcx::vm::object::StringObj;
use xcx::vm::opcode::{Chunk, OpCode};
use xcx::vm::{SharedContext, VM, Value};

fn parse_chunk() -> Arc<Chunk> {
    let bytecode = vec![
        OpCode::GetVar { dst: 0, idx: 23 },
        OpCode::JsonParse { dst: 1, src: 0 },
        OpCode::LoadConst { dst: 2, idx: 0 },
        OpCode::SetVar { idx: 24, src: 2 },
        OpCode::Return { src: 1 },
    ];
    let spans = vec![Default::default(); bytecode.len()];
    Arc::new(Chunk::new(bytecode, spans, false, 3, "json_parse_cache".into(), 0))
}

fn parse(vm: &Arc<VM>, chunk: &Arc<Chunk>) -> Option<Value> {
    vm.set_global(24, Value::from_bool(false));
    vm.run(Arc::clone(chunk), SharedContext {
        constants: Arc::new(vec![Value::from_bool(true)]),
        functions: Arc::new(Vec::new()),
        http_req: None,
    }, &[])
}

fn set_input(vm: &VM, input: &str) -> Arc<StringObj> {
    let source = Arc::new(StringObj::new(input.as_bytes().to_vec()));
    let value = Value::from_string(Arc::clone(&source));
    vm.set_global(23, value);
    unsafe { value.dec_ref(); }
    source
}

#[test]
fn every_rejected_parse_raises_again_and_aborts_before_assigning_a_result() {
    let inputs = [
        "{ definitely not json".to_owned(), "{".to_owned(),
        "[1,]".to_owned(), "tru".to_owned(), "\"unfinished".to_owned(),
        format!("{}{{", " ".repeat(16383)),
        format!("{}{{", " ".repeat(16384)),
    ];
    for disable_jit in [true, false] {
        let mut runtime = VM::new();
        runtime.jit_threshold = 1;
        runtime.disable_jit.store(disable_jit, Ordering::Release);
        let vm = Arc::new(runtime);
        let chunk = parse_chunk();
        for (input_index, input) in inputs.iter().enumerate() {
            let source = set_input(&vm, input);
            for attempt in 0..4 {
                let _scope = RequestExecutionScope::enter();
                let returned = parse(&vm, &chunk);
                let raised = take_request_fatal();
                if let Some(value) = returned { unsafe { value.dec_ref(); } }
                assert!(returned.is_none(), "input={input_index}, attempt={attempt}, no_jit={disable_jit}");
                assert!(!raised, "R305 must be recoverable: input={input_index}, attempt={attempt}, no_jit={disable_jit}");
                assert_eq!(vm.error_count.load(Ordering::SeqCst), attempt + 1 + input_index * 4);
                assert!(vm.get_global(24).is_bool_false(), "execution continued after R305");
                assert_eq!(Arc::strong_count(&source), 2, "parse retained an input reference");
            }
            vm.set_global(23, Value::from_bool(false));
            assert_eq!(Arc::strong_count(&source), 1);
        }
        assert_eq!(chunk.jit_ptr.load(Ordering::Acquire).is_null(), disable_jit);
    }
}

#[test]
fn a_valid_json_false_remains_a_successful_cached_result() {
    for disable_jit in [true, false] {
        let mut runtime = VM::new();
        runtime.jit_threshold = 1;
        runtime.disable_jit.store(disable_jit, Ordering::Release);
        let vm = Arc::new(runtime);
        let chunk = parse_chunk();
        let source = set_input(&vm, "false");
        for _ in 0..4 {
            let _scope = RequestExecutionScope::enter();
            let returned = parse(&vm, &chunk).expect("valid JSON result");
            assert!(returned.is_bool_false());
            assert!(!take_request_fatal());
            assert_eq!(vm.get_global(24), Value::from_bool(true));
            assert_eq!(Arc::strong_count(&source), 2);
        }
        vm.set_global(23, Value::from_bool(false));
        assert_eq!(Arc::strong_count(&source), 1);
        assert_eq!(chunk.jit_ptr.load(Ordering::Acquire).is_null(), disable_jit);
    }
}
