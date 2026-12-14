#[path = "common/artifacts.rs"]
mod artifacts;

use std::fs;
use std::process::Command;
use std::sync::Arc;
use xcx::compiler::{CompileContext, CompiledProgram, Compiler};
use xcx::frontend::parser::Parser;
use xcx::intern::Interner;
use xcx::jit::analysis::{analyze_chunk_locals, analyze_chunk_locals_init, analyze_chunk_read_locals};
use xcx::mail::contract::MessageFieldKind;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::{OpCode, VM, Value};
use xcx::vm::object::StringObj;

fn compile(compiler: &mut Compiler, source: &str) -> (CompiledProgram, Interner) {
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
    (compiled, interner)
}

#[test]
fn deduplication_releases_the_incoming_reference_and_chunks_keep_the_pool_alive() {
    let mut compiler = Compiler::new();
    let mut interner = Interner::new();
    let stored = Arc::new(StringObj::new(b"message".to_vec()));
    let duplicate = Arc::new(StringObj::new(b"message".to_vec()));
    let mut compile_context = CompileContext {
        constants: &mut compiler.constants,
        string_constants: &mut compiler.string_constants,
        numeric_constants: &mut compiler.numeric_constants,
        functions: &mut compiler.functions,
        func_indices: &compiler.func_indices,
        globals: &compiler.globals,
        global_types: &compiler.global_types,
        interner: &mut interner,
    };
    let first = compile_context.add_constant(Value::from_string(Arc::clone(&stored)));
    let second = compile_context.add_constant(Value::from_string(Arc::clone(&duplicate)));
    assert_eq!(first, second);
    assert_eq!(Arc::strong_count(&duplicate), 1);

    let (program, _) = compile(&mut compiler, "func message(-> s) { return \"message\"; }");
    let function = Arc::clone(&program.functions()[0]);
    let default = function.ret_default.unwrap().as_string();
    assert_eq!(Arc::strong_count(&stored), 2);
    assert_eq!(Arc::strong_count(&default), 2);
    drop(program);
    assert_eq!(Arc::strong_count(&stored), 2);
    assert_eq!(Arc::strong_count(&default), 2);
    drop(function);
    assert_eq!(Arc::strong_count(&stored), 1);
    assert_eq!(Arc::strong_count(&default), 1);
}

#[test]
fn repeated_compilations_on_one_vm_release_constant_pools() {
    let vm = Arc::new(VM::new());
    for index in 0..32 {
        let source = format!(
            "func concat(-> s) {{ return s({index}) + \"units\"; }} s: result = concat();"
        );
        let mut compiler = Compiler::new();
        compiler.disable_inline = true;
        let (compiled, mut interner) = compile(&mut compiler, &source);
        let literal = compiled.constants().iter().filter(|value| value.is_string())
            .map(Value::as_string).find(|string| string.data == b"units").unwrap();
        let slot = compiler.globals[&interner.intern("result")];
        let native_entry = Arc::clone(&compiled.entry().jit_ptr);
        let native_function = Arc::clone(&compiled.functions()[0].jit_ptr);
        assert_eq!(Arc::strong_count(&literal), 2);
        vm.run_compiled(compiled);
        assert!(!native_entry.load(std::sync::atomic::Ordering::Acquire).is_null());
        assert!(!native_function.load(std::sync::atomic::Ordering::Acquire).is_null());
        assert_eq!(vm.get_global(slot).as_string().data, format!("{index}units").as_bytes());
        assert_eq!(Arc::strong_count(&literal), 1);
    }
}

#[test]
fn mail_register_reads_follow_opcode_metadata_before_marking_the_destination() {
    let op = OpCode::MailSend {
        dst: 41,
        receiver: 41,
        base: 42,
        fields: MessageFieldKind::To.mask() | MessageFieldKind::Attachments.mask(),
    };
    let mut expected = Vec::new();
    op.src_regs(&mut expected);
    assert_eq!(expected, [41, 42, 49]);
    assert_eq!(analyze_chunk_read_locals(&[op]), expected);
    assert_eq!(analyze_chunk_locals(&[op]), expected);
    let mut initialized = analyze_chunk_locals_init(&[op], 0);
    initialized.sort_unstable();
    assert_eq!(initialized, expected);
}

#[test]
fn nested_errors_use_the_native_callees_source_location() {
    let directory = artifacts::ArtifactDirectory::new("phase_five_source_locations");
    let script = directory.join("location.xcx");
    let missing = "XCX_PHASE_FIVE_UNSET_SOURCE_LOCATION_PROBE";
    fs::write(&script, format!(
        "func lookup(s: key -> s) {{\n    return env.get(key);\n}}\n\
         func invoke(s: key -> s) {{\n    return lookup(key);\n}}\n\
         >! invoke(\"{missing}\");\n"
    )).unwrap();
    let run = |mode| {
        let result = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(["--no-inline", mode]).arg(&script).env_remove(missing).output().unwrap();
        assert!(!result.status.success());
        String::from_utf8(result.stderr).unwrap()
    };
    let interpreted = run("--no-jit");
    let native = run("--threshold=1");
    assert!(interpreted.contains("[line: 2,"), "{interpreted}");
    assert_eq!(native, interpreted);
    directory.complete();
}

#[test]
fn native_code_holds_and_releases_the_spans_it_addresses() {
    let mut jit = xcx::vm::JIT::new();
    let (program, _) = compile(&mut Compiler::new(), ">! env.get(\"XCX_SPAN_OWNER_PROBE\");");
    let observer = Arc::downgrade(&program.entry().spans);
    let pointer = jit.compile_method(
        0, u32::MAX, program.entry(), program.constants(), program.functions(), "span_probe",
    ).unwrap();
    assert!(!pointer.is_null());
    drop(program);
    assert!(observer.upgrade().is_some());
    drop(jit);
    assert!(observer.upgrade().is_none());
}
