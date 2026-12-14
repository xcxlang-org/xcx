#[path = "common/mod.rs"]
pub mod common;

use std::collections::HashSet;
use std::sync::Arc;
use xcx::jit::analysis::analyze_global_slot_accesses;
use xcx::vm::opcode::{Chunk, MethodKind, OpCode};

fn chunk(code: Vec<OpCode>) -> Arc<Chunk> {
    Arc::new(Chunk::new(code, vec![], false, 4, "summary".into(), 0))
}

fn assert_modes(name: &str, source: &str, expected: &str) {
    for (suffix, flags) in [
        ("jit", vec!["--no-inline", "--threshold=1"]),
        ("interpreter", vec!["--no-inline", "--no-jit"]),
    ] {
        let result = common::run_source(&format!("{name}_{suffix}"), source, &flags);
        assert!(result.ok(), "{}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).trim(), expected);
    }
}

#[test]
fn global_accesses_close_recursive_call_graphs() {
    let functions = vec![
        chunk(vec![
            OpCode::GetVar { dst: 0, idx: 7 },
            OpCode::Call { dst: 0, func_idx: 1, base: 0, arg_count: 0 },
            OpCode::Return { src: 0 },
        ]),
        chunk(vec![
            OpCode::SetVar { idx: 9, src: 0 },
            OpCode::Call { dst: 0, func_idx: 0, base: 0, arg_count: 0 },
            OpCode::Return { src: 0 },
        ]),
        chunk(vec![OpCode::ReturnVoid]),
    ];
    let accesses = analyze_global_slot_accesses(&functions);
    let expected = Some(HashSet::from([7, 9]));
    assert_eq!(accesses[0], expected);
    assert_eq!(accesses[1], expected);
    assert_eq!(accesses[2], Some(HashSet::new()));
}

#[test]
fn indirect_unknown_and_unclassified_effects_remain_opaque() {
    let functions = vec![
        chunk(vec![
            OpCode::Call { dst: 0, func_idx: 1, base: 0, arg_count: 0 },
            OpCode::ReturnVoid,
        ]),
        chunk(vec![
            OpCode::MethodCall { dst: 0, kind: MethodKind::Run, base: 0, arg_count: 0 },
            OpCode::ReturnVoid,
        ]),
        chunk(vec![
            OpCode::Call { dst: 0, func_idx: 99, base: 0, arg_count: 0 },
            OpCode::ReturnVoid,
        ]),
        chunk(vec![OpCode::LoadHaltPayload { dst: 0 }, OpCode::ReturnVoid]),
    ];
    assert_eq!(analyze_global_slot_accesses(&functions), vec![None; 4]);
}

#[test]
fn modified_globals_survive_disjoint_calls_and_loop_exit() {
    assert_modes("promoted_disjoint_calls", r#"
i: total = 0;
func increment(i: value -> i) { return value + 1; }
for n in 1 to 100 do
    total = total + increment(n);
end
>! total;
"#, "5150");
}

#[test]
fn nested_calls_preserve_break_and_continue_state() {
    assert_modes("promoted_nested_calls", r#"
i: total = 0;
func increment(i: value -> i) { return value + 1; }
for outer in 1 to 4 do
    for inner in 1 to 20 do
        if (inner % 4 == 0) then continue; end
        total = total + increment(2);
        if (inner == 17) then break; end
    end
end
>! total;
"#, "156");
}

#[test]
fn transitive_reads_and_writes_keep_memory_synchronized() {
    assert_modes("promoted_interfering_calls", r#"
i: incoming = 0;
i: changed = 0;
i: total = 0;
func read_value(-> i) { return incoming; }
func relay(-> i) { return read_value(); }
func increment(-> i) { changed = changed + 1; return changed; }
for n in 1 to 32 do
    incoming = n;
    total = total + relay() + increment();
end
>! total;
>! incoming;
>! changed;
"#, "1056\n32\n32");
}

#[test]
fn opaque_fiber_callbacks_observe_caller_writes() {
    assert_modes("promoted_fiber_callback", r#"
i: shared = 0;
i: total = 0;
fiber advance() { shared = shared + 1; yield; }
func apply(-> i) {
    fiber: work = advance();
    work.run();
    return shared;
}
for n in 1 to 100 do
    shared = n;
    total = total + apply();
end
>! total;
>! shared;
"#, "5150\n101");
}

#[test]
fn caught_arithmetic_halts_publish_modified_loop_globals() {
    assert_modes("promoted_call_halt", r#"
i: shared = 0;
func divide(i: value -> i) { return 100 / (60 - value); }
func accumulate(-> i) {
    for n in 1 to 100 do
        shared = n;
        i: result = divide(n);
    end
    return shared;
}
fiber recover(-> i) {
    return accumulate();
on halt.error as message;
    yield shared;
end
}
fiber:i: work = recover();
>! work.next();
work.next();
"#, "60");
}

#[test]
fn pointer_globals_remain_owned_through_disjoint_calls() {
    assert_modes("promoted_pointer_global", r#"
s: latest = "start";
i: total = 0;
func increment(i: value -> i) { return value + 1; }
for n in 1 to 100 do
    latest = "before";
    total = total + increment(n);
    latest = "after";
end
>! latest;
>! total;
"#, "after\n5150");
}
