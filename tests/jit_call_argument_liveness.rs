use xcx::jit::analysis::{analyze_chunk_locals, analyze_chunk_locals_init, analyze_chunk_read_locals};
use xcx::vm::opcode::OpCode;

#[test]
fn calls_read_only_their_actual_argument_registers() {
    for (base, count) in [(0, 0), (255, 0), (4, 1), (12, 8), (254, 2), (0, 255)] {
        for op in [
            OpCode::Call { dst: 255, func_idx: 0, base, arg_count: count },
            OpCode::FiberCreate { dst: 255, func_idx: 0, base, arg_count: count },
        ] {
            let expected: Vec<_> = (0..count).map(|offset| base + offset).collect();
            assert_eq!(analyze_chunk_read_locals(&[op.clone()]), expected);
            let mut initial = analyze_chunk_locals_init(&[op.clone()], 0);
            initial.sort_unstable();
            assert_eq!(initial, expected);
            let mut used = expected;
            used.push(255);
            used.sort_unstable();
            used.dedup();
            assert_eq!(analyze_chunk_locals(&[op]), used);
        }
    }
}

#[test]
fn arguments_are_read_before_an_overlapping_destination_is_written() {
    let code = [
        OpCode::Call { dst: 4, func_idx: 0, base: 4, arg_count: 2 },
        OpCode::Call { dst: 5, func_idx: 0, base: 4, arg_count: 2 },
    ];
    assert_eq!(analyze_chunk_read_locals(&code), [4, 5]);
    let mut initial = analyze_chunk_locals_init(&code, 0);
    initial.sort_unstable();
    assert_eq!(initial, [4, 5]);
}
