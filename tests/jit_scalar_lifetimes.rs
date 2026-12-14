use xcx::jit::analysis::analyze_scalar_lifetimes;
use xcx::vm::opcode::{OpCode, TypeTag};
use xcx::vm::value::Value;

fn scalar(state: &[u64; 4], reg: u8) -> bool {
    state[reg as usize / 64] & (1_u64 << (reg % 64)) != 0
}

#[test]
fn scalar_overwrite_does_not_skip_release_of_the_previous_owned_value() {
    let code = [
        OpCode::GetVar { dst: 3, idx: 0 },
        OpCode::LoadConst { dst: 3, idx: 0 },
        OpCode::ReturnVoid,
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let states = analyze_scalar_lifetimes(&code, &[Value::from_i64(7)], 0, &types);
    assert!(!scalar(&states[0], 3));
    assert!(!scalar(&states[1], 3));
    assert!(scalar(&states[2], 3));
}

#[test]
fn a_possible_heap_value_on_either_branch_prevents_scalar_cleanup_elision() {
    let code = [
        OpCode::JumpIfFalse { src: 0, target: 3 },
        OpCode::GetVar { dst: 4, idx: 0 },
        OpCode::Jump { target: 4 },
        OpCode::LoadConst { dst: 4, idx: 0 },
        OpCode::ReturnVoid,
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let states = analyze_scalar_lifetimes(&code, &[Value::from_bool(false)], 1, &types);
    assert!(!scalar(&states[4], 4));
    assert!(!scalar(&states[4], 0));
}

#[test]
fn backedges_invalidate_an_initial_scalar_fact_when_later_iterations_own_heap_values() {
    let code = [
        OpCode::LoadConst { dst: 1, idx: 0 },
        OpCode::JumpIfFalse { src: 0, target: 4 },
        OpCode::GetVar { dst: 1, idx: 0 },
        OpCode::Jump { target: 1 },
        OpCode::ReturnVoid,
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let states = analyze_scalar_lifetimes(&code, &[Value::from_i64(1)], 1, &types);
    assert!(!scalar(&states[1], 1));
    assert!(!scalar(&states[4], 1));
}

#[test]
fn possibly_heap_results_keep_the_old_destination_owned_during_failure_cleanup() {
    let code = [
        OpCode::LoadConst { dst: 2, idx: 0 },
        OpCode::Call { dst: 2, func_idx: 0, base: 0, arg_count: 0 },
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let states = analyze_scalar_lifetimes(&code, &[Value::from_i64(1)], 0, &types);
    assert!(scalar(&states[0], 2));
    assert!(!scalar(&states[1], 2));
    assert!(!scalar(&states[2], 2));
}

#[test]
fn implicit_exit_keeps_only_scalar_values_exempt_from_cleanup() {
    let code = [
        OpCode::GetVar { dst: 2, idx: 0 },
        OpCode::LoadConst { dst: 3, idx: 0 },
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let states = analyze_scalar_lifetimes(&code, &[Value::from_bool(false)], 0, &types);
    assert_eq!(states.len(), code.len() + 1);
    assert!(!scalar(&states[2], 2));
    assert!(scalar(&states[2], 3));
}

#[test]
fn unreachable_code_cannot_supply_an_exit_proof() {
    let code = [
        OpCode::ReturnVoid,
        OpCode::LoadConst { dst: 0, idx: 0 },
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let states = analyze_scalar_lifetimes(&code, &[Value::from_i64(1)], 0, &types);
    assert_eq!(states[1], [0; 4]);
    assert_eq!(states[2], [0; 4]);
}
