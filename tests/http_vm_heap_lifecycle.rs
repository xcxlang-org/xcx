#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

use std::sync::{Arc, atomic::Ordering, mpsc};
use std::thread;
use std::time::Duration;

use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::core::vm::{SharedContext, VM};
use xcx::vm::object::StringObj;
use xcx::vm::value::Value;

#[test]
fn compiled_http_batches_release_live_allocations_in_all_execution_modes() {
    for disable_jit in [false, true] {
        for disable_inline in [false, true] {
            let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
            let address = peer.server_addr().to_ip().unwrap();
            let (release, finished) = mpsc::channel();
            let worker = thread::spawn(move || {
                let suffix = "x".repeat(192 * 1024);
                for index in 0..544 {
                    let request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
                    let body = format!(r#"{{"id":7,"key_{index}_{suffix}":0}}"#);
                    request.respond(tiny_http::Response::from_string(body)).unwrap();
                }
                finished.recv_timeout(Duration::from_secs(10)).unwrap();
            });
            let source = include_str!("fixtures/runtime/http_heap_lifecycle.xcx");
            let mut parser = Parser::new(source);
            let mut syntax = parser.parse_program();
            assert!(!parser.has_error);
            let mut interner = parser.into_interner();
            let diagnostics = Checker::new(&interner).check(&mut syntax, &mut SymbolTable::new());
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            let mut compiler = Compiler::new();
            compiler.disable_inline = disable_inline;
            let (_, constants, functions) = compiler.try_compile(&syntax, &mut interner).unwrap();
            let batch = functions.iter().find(|function| function.name == "read_http_batch").unwrap().clone();
            let context = SharedContext { constants, functions, http_req: None };
            let mut vm = VM::new();
            vm.disable_jit.store(disable_jit, Ordering::Release);
            vm.jit_threshold = 1;
            let vm = Arc::new(vm);
            let url = Arc::new(StringObj::new(format!("http://{address}/").into_bytes()));
            let url_value = Value::from_string(Arc::clone(&url));
            let run = |count| {
                let result = vm.run(batch.clone(), context.clone(), &[url_value, Value::from_i64(count)]).unwrap();
                assert!(result.is_int());
                assert_eq!(result.as_i64(), count);
            };
            run(32);
            let mut before = xcx::runtime::memory::sample_process_memory().unwrap();
            for _ in 0..2 {
                let heap = heap_measurement::measure(|| run(256));
                let after = xcx::runtime::memory::sample_process_memory().unwrap();
                println!("HTTP compiled jit={} inline={} {heap:?}; before={before:?}, after={after:?}", !disable_jit, !disable_inline);
                assert!(heap.retained_bytes < 1024 * 1024, "{heap:?}");
                assert!(heap.peak_bytes < 4 * 1024 * 1024, "{heap:?}");
                before = after;
            }
            assert_eq!(Arc::strong_count(&url), 2);
            assert_eq!(vm.error_count.load(Ordering::Acquire), 0);
            release.send(()).unwrap();
            worker.join().unwrap();
            unsafe {
                url_value.dec_ref();
                for value in context.constants.iter() { value.dec_ref(); }
                for function in context.functions.iter() {
                    if let Some(value) = function.ret_default { value.dec_ref(); }
                }
            }
        }
    }
}
