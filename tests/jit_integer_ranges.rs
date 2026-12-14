#[path = "common/mod.rs"]
pub mod common;

use xcx::jit::analysis::analyze_nonnegative_remainders;
use xcx::vm::opcode::{OpCode, TypeTag};
use xcx::vm::value::Value;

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
fn bounded_global_recurrence_reaches_a_nonnegative_fixed_point() {
    let code = vec![
        OpCode::LoadConst { dst: 0, idx: 0 },
        OpCode::SetVar { idx: 0, src: 0 },
        OpCode::LoadConst { dst: 1, idx: 1 },
        OpCode::LoadConst { dst: 2, idx: 2 },
        OpCode::LoadConst { dst: 3, idx: 3 },
        OpCode::GetVar { dst: 0, idx: 0 },
        OpCode::Mul { dst: 0, src1: 0, src2: 1 },
        OpCode::Add { dst: 0, src1: 0, src2: 2 },
        OpCode::Mod { dst: 0, src1: 0, src2: 3 },
        OpCode::SetVar { idx: 0, src: 0 },
        OpCode::Jump { target: 5 },
    ];
    let types = vec![[TypeTag::Int; 256]; code.len()];
    for (seed, expected) in [(1, true), (-1, false)] {
        let constants = [seed, 1103515245, 12345, 2147483648].map(Value::from_i64);
        let result = analyze_nonnegative_remainders(&code, &constants, &types);
        assert_eq!(result[8], expected);
    }
}

#[test]
fn bounded_state_and_checksum_match_the_interpreter() {
    let mut state = 1_i64;
    let mut checksum = 0_i64;
    for _ in 0..32 {
        state = (state * 1103515245 + 12345) % 2147483648;
        checksum = (checksum + state) % 2147483648;
    }
    assert_modes("range_bounded_checksum", r#"
i: state = 1;
i: checksum = 0;
for n in 1 to 32 do
    state = (state * 1103515245 + 12345) % 2147483648;
    checksum = (checksum + state) % 2147483648;
end
>! state;
>! checksum;
"#, &format!("{state}\n{checksum}"));
}

#[test]
fn wrapping_addition_does_not_keep_a_nonnegative_fact() {
    let mut value = i64::MAX;
    let mut expected = Vec::new();
    for _ in 0..4 {
        value = value.wrapping_add(1);
        expected.push((value % 65536).to_string());
    }
    assert_modes("range_wrapping_add", r#"
i: value = 9223372036854775807;
for n in 1 to 4 do
    value = value + 1;
    >! value % 65536;
end
"#, &expected.join("\n"));
}

#[test]
fn control_flow_joins_include_negative_values() {
    assert_modes("range_branch_join", r#"
i: value = 65537;
for n in 1 to 6 do
    if (n % 2 == 0) then
        value = -65537;
    else
        value = 65537;
    end
    >! value % 65536;
end
"#, "1\n-1\n1\n-1\n1\n-1");
}

#[test]
fn calls_invalidate_global_range_facts() {
    assert_modes("range_call_global", r#"
i: value = 65537;
func change(-> i) { value = -65537; return 0; }
>! change();
>! value % 65536;
"#, "0\n-1");
}
