#[path = "common/mod.rs"]
pub mod common;

use xcx::jit::analysis::analyze_scalar_locals;
use xcx::vm::opcode::{OpCode, TypeTag};
use xcx::vm::value::Value;

#[test]
fn scalar_definitions_remain_scalar_across_unknown_type_joins() {
    let code = [
        OpCode::LoadConst { dst: 4, idx: 0 },
        OpCode::JumpIfFalse { src: 0, target: 4 },
        OpCode::LoadConst { dst: 4, idx: 1 },
        OpCode::Jump { target: 4 },
        OpCode::Move { dst: 5, src: 4 },
        OpCode::ReturnVoid,
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let result = analyze_scalar_locals(&code, &[Value::from_bool(false), Value::from_i64(7)], 1, &types);
    assert!(!result[0]);
    assert!(result[4]);
    assert!(result[5]);
}

#[test]
fn heap_definitions_invalidate_reverse_move_dependencies_to_a_fixed_point() {
    let code = [
        OpCode::Move { dst: 3, src: 2 },
        OpCode::Move { dst: 2, src: 1 },
        OpCode::Move { dst: 1, src: 0 },
        OpCode::EnvGet { dst: 0, src: 4 },
        OpCode::Jump { target: 0 },
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let result = analyze_scalar_locals(&code, &[], 0, &types);
    assert_eq!(&result[..4], &[false; 4]);
}

#[test]
fn overwritten_parameters_and_reused_heap_registers_remain_owned() {
    let code = [
        OpCode::CastInt { dst: 0, src: 0 },
        OpCode::LoadConst { dst: 1, idx: 0 },
        OpCode::Call { dst: 1, func_idx: 0, base: 0, arg_count: 1 },
        OpCode::LoadConst { dst: 1, idx: 0 },
        OpCode::ReturnVoid,
    ];
    let types = vec![[TypeTag::Int; 256]; code.len()];
    let result = analyze_scalar_locals(&code, &[Value::from_i64(3)], 1, &types);
    assert!(!result[0]);
    assert!(!result[1]);
}

#[test]
fn numeric_arithmetic_proves_scalars_but_dynamic_string_and_date_arithmetic_do_not() {
    for (left, right, expected) in [
        (TypeTag::Int, TypeTag::Int, true),
        (TypeTag::Float, TypeTag::Int, true),
        (TypeTag::String, TypeTag::Int, false),
        (TypeTag::Date, TypeTag::Int, false),
        (TypeTag::Unknown, TypeTag::Int, false),
    ] {
        let code = [OpCode::Add { dst: 2, src1: 0, src2: 1 }];
        let mut row = [TypeTag::Unknown; 256];
        row[0] = left;
        row[1] = right;
        let result = analyze_scalar_locals(&code, &[], 2, &[row]);
        assert_eq!(result[2], expected, "{left:?} + {right:?}");
    }
}

#[test]
fn multi_result_instructions_preserve_heap_rows_and_string_mutations() {
    let code = [
        OpCode::IncLocalLoopNext { inc_reg: 2, reg: 3, limit_reg: 0, target: 0 },
        OpCode::DecLocalLoopPrev { dec_reg: 4, reg: 5, limit_reg: 0, target: 0 },
        OpCode::TableIter { tbl_reg: 1, idx_reg: 6, row_reg: 7, limit_reg: 8, target: 0 },
        OpCode::StrAppendLocal { local_idx: 9, src: 7 },
    ];
    let types = vec![[TypeTag::Unknown; 256]; code.len()];
    let result = analyze_scalar_locals(&code, &[], 2, &types);
    assert!(result[2..7].iter().all(|scalar| *scalar));
    assert!(!result[7]);
    assert!(result[8]);
    assert!(!result[9]);
}

#[test]
fn an_unavailable_constant_cannot_establish_a_scalar_proof() {
    let result = analyze_scalar_locals(&[OpCode::LoadConst { dst: 3, idx: 1 }], &[], 0, &[]);
    assert!(!result[3]);
}

#[test]
fn nested_loop_temporaries_preserve_results_and_heap_values_in_all_execution_modes() {
    let source = include_str!("fixtures/runtime/scalar_loop_ownership.xcx");
    for (name, flags) in [
        ("scalar_ownership_jit", vec!["--threshold=1"]),
        ("scalar_ownership_noinline", vec!["--threshold=1", "--no-inline"]),
        ("scalar_ownership_interpreter", vec!["--no-jit"]),
        ("scalar_ownership_interpreter_noinline", vec!["--no-jit", "--no-inline"]),
    ] {
        let output = common::run_source(name, source, &flags);
        assert!(output.ok(), "{}\n{}", output.stdout, output.stderr);
        assert_eq!(common::normalize(&output.stdout).trim(), "retained:0\nretained:9\nretained");
    }
}
