use std::sync::Arc;
use std::sync::atomic::Ordering;

use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::VM;

#[test]
fn native_calls_own_successful_results_and_release_aborted_frames() {
    for callee in ["fail_or_return", "forward"] {
        for should_fail in [false, true] {
            let source = format!(r#"
func fail_or_return(s: message, b: should_fail -> s) {{
    if (should_fail) then
        halt.error >! message;
    end
    return message;
}}
func forward(s: message, b: should_fail -> s) {{
    return fail_or_return(message, should_fail);
}}
s: payload = "owned payload";
s: result = {callee}(payload, {should_fail});
s: after_call = "completed";
"#);
            let mut parser = Parser::new(&source);
            let mut program = parser.parse_program();
            assert!(!parser.has_error);
            let mut interner = parser.into_interner();
            let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
            assert!(errors.is_empty(), "{errors:?}");

            let mut compiler = Compiler::new();
            compiler.disable_inline = true;
            let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
            let native_entry = Arc::clone(&compiled.entry().jit_ptr);
            assert_eq!(compiled.functions().len(), 2);
            let observed_defaults: Vec<_> = compiled.functions().iter().map(|chunk| {
                let default = chunk.ret_default.unwrap().as_string();
                (Arc::clone(&chunk.jit_ptr), Arc::downgrade(&default))
            }).collect();
            let payload_slot = compiler.globals[&interner.intern("payload")];
            let result_slot = compiler.globals[&interner.intern("result")];
            let after_slot = compiler.globals[&interner.intern("after_call")];
            let mut runtime = VM::new();
            runtime.jit_threshold = 1;
            let vm = Arc::new(runtime);
            let returned = vm.run_compiled(compiled);
            assert!(!native_entry.load(Ordering::Acquire).is_null());
            assert!(!observed_defaults[0].0.load(Ordering::Acquire).is_null());
            if callee == "forward" {
                assert!(!observed_defaults[1].0.load(Ordering::Acquire).is_null());
            }
            assert_eq!(vm.error_count.load(Ordering::Acquire), usize::from(should_fail));
            let payload = vm.get_global(payload_slot).as_string();
            let observed_payload = Arc::downgrade(&payload);
            if should_fail {
                assert!(returned.is_none());
                assert!(vm.get_global(result_slot).is_bool_false());
                assert!(vm.get_global(after_slot).is_bool_false());
            } else {
                let result = vm.get_global(result_slot).as_string();
                assert!(Arc::ptr_eq(&payload, &result));
                assert_eq!(result.data, b"owned payload");
                assert_eq!(vm.get_global(after_slot).as_string().data, b"completed");
                unsafe { if let Some(value) = returned { value.dec_ref(); } }
            }
            for (_, default) in &observed_defaults {
                assert_eq!(default.strong_count(), 0, "{callee}: aborted calls must not retain defaults");
            }
            drop(payload);
            drop(vm);
            assert!(observed_payload.upgrade().is_none(), "{callee}: the VM must release its payload");
            for (_, default) in observed_defaults {
                assert_eq!(default.strong_count(), 0);
            }
        }
    }
}
