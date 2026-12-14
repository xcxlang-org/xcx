use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::core::vm::{ExecutionSession, SharedContext, VM};
use xcx::vm::object::MailObj;
use xcx::vm::opcode::{Chunk, OpCode};
use xcx::vm::value::Value;

struct Program {
    vm: Arc<VM>,
    entry: Arc<Chunk>,
    context: SharedContext,
    globals: HashMap<String, usize>,
}

impl Program {
    fn execute(fixture: &str, disable_jit: bool, disable_inline: bool) -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail").join(fixture);
        let source = std::fs::read_to_string(path).unwrap();
        let mut parser = Parser::new(&source);
        let mut syntax = parser.parse_program();
        assert!(!parser.has_error);
        let mut interner = parser.into_interner();
        let errors = Checker::new(&interner).check(&mut syntax, &mut SymbolTable::new());
        assert!(errors.is_empty(), "{errors:?}");
        let mut compiler = Compiler::new();
        compiler.disable_inline = disable_inline;
        let (chunk, constants, functions) = compiler.compile(&syntax, &mut interner);
        let globals = compiler.globals.iter().map(|(name, slot)| (interner.lookup(*name).to_owned(), *slot)).collect();
        let vm = Arc::new(VM::new());
        vm.disable_jit.store(disable_jit, Ordering::Release);
        let context = SharedContext { constants, functions, http_req: None };
        let entry = Arc::new(chunk);
        if let Some(returned) = vm.run(Arc::clone(&entry), context.clone(), &[]) { unsafe { returned.dec_ref(); } }
        assert_eq!(vm.error_count.load(Ordering::SeqCst), 0);
        assert_eq!(vm.mail_resources().usage().workspace_bytes, 0);
        Self { vm, entry, context, globals }
    }

    fn mail(&self, name: &str) -> Arc<MailObj> {
        let value = self.vm.get_global(self.globals[name]);
        assert!(value.is_mail(), "{name}");
        value.as_mail()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        for value in self.context.constants.iter() { unsafe { value.dec_ref(); } }
    }
}

fn modes(test: impl Fn(bool, bool) + Send + 'static) {
    std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
        for disable_jit in [false, true] {
            for disable_inline in [false, true] { test(disable_jit, disable_inline); }
        }
    }).unwrap().join().unwrap();
}

#[test]
fn declaration_identity_survives_copies_inlining_hot_calls_and_distinct_configuration() {
    modes(|disable_jit, disable_inline| {
        let program = Program::execute("declaration_identity.xcx", disable_jit, disable_inline);
        let first = program.mail("first_mail");
        let second = program.mail("second_mail");
        let forwarded = program.mail("forwarded_mail");
        let copied = program.mail("copied_mail");
        let distinct = program.mail("distinct_mail");
        let latest = program.mail("latest_mail");
        assert_ne!(first.declaration, 0);
        for handle in [&second, &forwarded, &copied, &latest] { assert_eq!(handle.declaration, first.declaration); }
        assert_ne!(distinct.declaration, first.declaration);
        assert!(Arc::ptr_eq(&first, &copied));
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!((first.config.port, second.config.port, forwarded.config.port, latest.config.port), (465, 587, 2465, 2525));
        let mut identities = HashSet::new();
        for function in std::iter::once(&program.entry).chain(program.context.functions.iter()) {
            for operation in function.bytecode.iter() {
                if let OpCode::MailInit { declaration, base, .. } = operation {
                    assert_ne!(*declaration, 0);
                    assert!(*base as usize + xcx::mail::contract::MAIL_FIELD_COUNT <= function.max_locals);
                    identities.insert(*declaration);
                }
            }
        }
        assert_eq!(identities, HashSet::from([first.declaration, distinct.declaration]));
    });
}

#[test]
fn request_snapshots_retain_identity_without_retaining_temporary_handles() {
    modes(|disable_jit, disable_inline| {
        let program = Program::execute("declaration_identity.xcx", disable_jit, disable_inline);
        let original = program.mail("first_mail");
        let factory = program.context.functions.iter().find(|chunk| chunk.name == "create_identity_mail").unwrap().clone();
        for _ in 0..100 {
            let mut session = ExecutionSession::fork(&program.vm);
            let returned = session.run(factory.clone(), program.context.clone(), &[Value::from_i64(587)]).unwrap();
            let handle = returned.as_mail();
            assert_eq!(handle.declaration, original.declaration);
            assert!(!Arc::ptr_eq(&handle, &original));
            let weak = Arc::downgrade(&handle);
            drop(handle);
            unsafe { returned.dec_ref(); }
            drop(session);
            assert!(weak.upgrade().is_none());
            assert_eq!(program.vm.mail_resources().usage().workspace_bytes, 0);
        }
        let constants = Arc::clone(&program.context.constants);
        let reading = Arc::new(Chunk::new(
            vec![OpCode::GetVar { dst: 0, idx: program.globals["copied_mail"] as u32 }, OpCode::Return { src: 0 }],
            vec![Default::default(); 2], false, 1, "read_mail_snapshot".into(), 0,
        ));
        let mut session = ExecutionSession::fork(&program.vm);
        let returned = session.run(reading, SharedContext { constants, functions: Arc::clone(&program.context.functions), http_req: None }, &[]).unwrap();
        assert!(Arc::ptr_eq(&returned.as_mail(), &original));
        drop(session);
        drop(program);
        assert_eq!(returned.as_mail().declaration, original.declaration);
        assert_eq!(returned.as_mail().config.from.data, b"sender@example.com");
        assert_eq!(Arc::strong_count(&original), 2);
        unsafe { returned.dec_ref(); }
        assert_eq!(Arc::strong_count(&original), 1);
    });
}

#[test]
fn credential_bindings_compile_to_names_without_environment_lookup_operations() {
    modes(|disable_jit, disable_inline| {
        let program = Program::execute("declaration_evaluation_order.xcx", disable_jit, disable_inline);
        let handle = program.mail("ordered_mail");
        assert_eq!(handle.config.user.as_ref().unwrap().name(), "XCX_MAIL_ABSENT_USER");
        assert_eq!(handle.config.pass.as_ref().unwrap().name(), "XCX_MAIL_ABSENT_PASS");
        for function in std::iter::once(&program.entry).chain(program.context.functions.iter()) {
            assert!(!function.bytecode.iter().any(|operation| matches!(operation, OpCode::EnvGet { .. })));
        }
    });
}
