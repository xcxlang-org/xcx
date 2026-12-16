use xcx::jit::analysis::analyze_live_locals;
use xcx::vm::opcode::{MethodKind, OpCode};

fn registers(mask: [u64; 4]) -> Vec<u8> {
    (0..256).filter(|&reg| mask[reg / 64] & (1_u64 << (reg % 64)) != 0)
        .map(|reg| reg as u8).collect()
}

#[test]
fn skipped_branch_preserves_the_string_read_by_a_later_append() {
    let bytecode = [
        OpCode::LoadConst { dst: 1, idx: 0 },
        OpCode::JumpIfFalse { src: 0, target: 5 },
        OpCode::Move { dst: 3, src: 1 },
        OpCode::LoadConst { dst: 4, idx: 1 },
        OpCode::MethodCall { dst: 3, kind: MethodKind::Split, base: 3, arg_count: 1 },
        OpCode::LoadConst { dst: 2, idx: 2 },
        OpCode::StrAppendLocal { local_idx: 1, src: 2 },
        OpCode::Return { src: 1 },
    ];
    let live = analyze_live_locals(&bytecode);
    assert_eq!(registers(live[0]), [0]);
    assert_eq!(registers(live[5]), [1]);
    assert_eq!(registers(live[6]), [1, 2]);
    assert_eq!(registers(live[7]), [1]);
}

#[test]
fn loop_backedges_keep_values_needed_on_the_next_iteration() {
    let bytecode = [
        OpCode::LoadConst { dst: 1, idx: 0 },
        OpCode::JumpIfFalse { src: 0, target: 5 },
        OpCode::LoadConst { dst: 2, idx: 1 },
        OpCode::StrAppendLocal { local_idx: 1, src: 2 },
        OpCode::Jump { target: 1 },
        OpCode::Return { src: 1 },
    ];
    let live = analyze_live_locals(&bytecode);
    assert_eq!(registers(live[1]), [0, 1]);
    assert_eq!(registers(live[3]), [0, 1, 2]);
    assert_eq!(registers(live[4]), [0, 1]);
}

#[test]
fn overlapping_call_destination_does_not_hide_its_input_arguments() {
    let bytecode = [
        OpCode::Call { dst: 4, func_idx: 0, base: 4, arg_count: 2 },
        OpCode::Return { src: 4 },
    ];
    let live = analyze_live_locals(&bytecode);
    assert_eq!(registers(live[0]), [4, 5]);
    assert_eq!(registers(live[1]), [4]);
}
