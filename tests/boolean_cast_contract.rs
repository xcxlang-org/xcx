#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use xcx::vm::core::vm::{SharedContext, VM};
use xcx::vm::object::{JsonObj, JsonVal, StringObj};
use xcx::vm::opcode::{Chunk, OpCode};
use xcx::vm::value::Value;

fn context() -> SharedContext {
    SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None }
}

fn conversion_chunk(destination: u8, replace_destination: bool) -> Arc<Chunk> {
    let mut bytecode = vec![OpCode::GetVar { dst: 0, idx: 23 }];
    if replace_destination {
        bytecode.push(OpCode::GetVar { dst: destination, idx: 24 });
    }
    bytecode.push(OpCode::CastBool { dst: destination, src: 0 });
    bytecode.push(OpCode::Return { src: destination });
    let spans = vec![Default::default(); bytecode.len()];
    Arc::new(Chunk::new(bytecode, spans, false, usize::from(destination) + 1, "boolean_conversion".into(), 0))
}

fn assert_mode(vm: &VM, chunk: &Chunk, disable_jit: bool) {
    assert_eq!(chunk.jit_ptr.load(Ordering::Acquire).is_null(), disable_jit);
    assert_eq!(vm.disable_jit.load(Ordering::Acquire), disable_jit);
    assert_eq!(vm.error_count.load(Ordering::Acquire), 0);
}

#[test]
fn scalar_and_null_conversions_return_boolean_values_in_both_engines() {
    let cases = [
        (Value::from_bool(false), false),
        (Value::from_bool(true), true),
        (Value::from_i64(0), true),
        (Value::from_i64(7), true),
        (Value::from_i64(-7), true),
        (Value::from_f64(0.0), true),
        (Value::from_f64(-1.5), true),
        (Value::from_date(0), true),
        (Value::from_json(Arc::new(JsonObj::new(JsonVal::Null))), true),
    ];
    for (value, expected) in cases {
        for disable_jit in [false, true] {
            for destination in [0, 1] {
                let vm = Arc::new(VM::new());
                vm.disable_jit.store(disable_jit, Ordering::Release);
                vm.set_global(23, value);
                let chunk = conversion_chunk(destination, false);
                let returned = vm.run(chunk.clone(), context(), &[]).unwrap();
                assert_eq!(returned, Value::from_bool(expected), "{value:?}, dst={destination}, no_jit={disable_jit}");
                assert_mode(&vm, &chunk, disable_jit);
            }
        }
        unsafe { value.dec_ref(); }
    }
}

fn assert_string_ownership(destination: u8, replace_destination: bool) {
    for disable_jit in [false, true] {
        let vm = Arc::new(VM::new());
        vm.disable_jit.store(disable_jit, Ordering::Release);
        let source = Arc::new(StringObj::new(b"source".to_vec()));
        let replaced = Arc::new(StringObj::new(b"replaced".to_vec()));
        let source_value = Value::from_string(source.clone());
        let replaced_value = Value::from_string(replaced.clone());
        vm.set_global(23, source_value);
        vm.set_global(24, replaced_value);
        let chunk = conversion_chunk(destination, replace_destination);
        for _ in 0..64 {
            let returned = vm.run(chunk.clone(), context(), &[]).unwrap();
            assert_eq!(Arc::strong_count(&source), 3, "source, no_jit={disable_jit}");
            assert_eq!(Arc::strong_count(&replaced), 3, "destination, no_jit={disable_jit}");
            assert_eq!(returned, Value::from_bool(true));
            assert_mode(&vm, &chunk, disable_jit);
        }
        vm.set_global(23, Value::from_bool(false));
        vm.set_global(24, Value::from_bool(false));
        unsafe { source_value.dec_ref(); replaced_value.dec_ref(); }
        assert_eq!(Arc::strong_count(&source), 1);
        assert_eq!(Arc::strong_count(&replaced), 1);
    }
}

#[test]
fn in_place_conversion_releases_the_consumed_string_reference() {
    assert_string_ownership(0, false);
}

#[test]
fn conversion_releases_an_owned_destination_and_preserves_a_distinct_source() {
    assert_string_ownership(1, true);
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn language_conversions_preserve_values_and_types_in_every_execution_mode() {
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    for flags in modes {
        let directory = ArtifactDirectory::new("boolean_cast_contract");
        let input = directory.join("program.xcx");
        std::fs::write(&input, include_str!("fixtures/runtime/boolean_cast_values.xcx")).unwrap();
        let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx")).args(*flags).arg(input)
            .current_dir(&directory)
            .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = process.0.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline, "boolean conversion timed out: {flags:?}");
            std::thread::sleep(Duration::from_millis(5));
        };
        let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', "");
        let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert!(stderr.is_empty(), "{flags:?}: {stderr}");
        assert_eq!(stdout, "true\ntrue\ntrue\ntrue\ntrue\ntrue\nfalse\ntrue\nbool\nbool\nbool\nbool\nCOMPLETE\n", "{flags:?}");
        directory.complete();
    }
}
