#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering as AtomicOrdering;
use xcx::vm::core::step::compare;
use xcx::vm::core::vm::{SharedContext, VM};
use xcx::vm::opcode::{Chunk, OpCode};
use xcx::vm::value::Value;

pub mod common;

fn cases() -> Vec<(i64, f64, Option<Ordering>)> {
    use Ordering::{Equal, Greater, Less};
    vec![
        (0, 0.0, Some(Equal)), (0, -0.0, Some(Equal)),
        (0, 0.5, Some(Less)), (0, -0.5, Some(Greater)),
        (0, 2.0, Some(Less)), (2, 0.0, Some(Greater)),
        (1, 1.0, Some(Equal)), (1, 1.5, Some(Less)),
        (-1, -1.0, Some(Equal)), (-1, -1.5, Some(Greater)),
        (0, f64::from_bits(1), Some(Less)), (0, -f64::from_bits(1), Some(Greater)),
        (9007199254740993, 9007199254740992.0, Some(Greater)),
        (9007199254740993, 9007199254740994.0, Some(Less)),
        (-9007199254740993, -9007199254740992.0, Some(Less)),
        (-9007199254740993, -9007199254740994.0, Some(Greater)),
        (i64::MAX, 9223372036854775808.0, Some(Less)),
        (i64::MAX, 9223372036854774784.0, Some(Greater)),
        (i64::MIN, -9223372036854775808.0, Some(Equal)),
        (i64::MIN + 1, -9223372036854775808.0, Some(Greater)),
        (i64::MIN, -9223372036854774784.0, Some(Less)),
        (i64::MIN, -9223372036854777856.0, Some(Greater)),
        (i64::MAX, f64::MAX, Some(Less)), (i64::MIN, -f64::MAX, Some(Greater)),
        (i64::MAX, f64::INFINITY, Some(Less)), (i64::MIN, f64::NEG_INFINITY, Some(Greater)),
        (0, f64::NAN, None), (i64::MAX, -f64::NAN, None),
    ]
}

fn operators() -> [OpCode; 6] {
    [
        OpCode::Equal { dst: 2, src1: 0, src2: 1 },
        OpCode::NotEqual { dst: 2, src1: 0, src2: 1 },
        OpCode::Less { dst: 2, src1: 0, src2: 1 },
        OpCode::LessEqual { dst: 2, src1: 0, src2: 1 },
        OpCode::Greater { dst: 2, src1: 0, src2: 1 },
        OpCode::GreaterEqual { dst: 2, src1: 0, src2: 1 },
    ]
}

fn expected(order: Option<Ordering>) -> [bool; 6] {
    [
        order == Some(Ordering::Equal), order != Some(Ordering::Equal),
        order == Some(Ordering::Less), matches!(order, Some(Ordering::Less | Ordering::Equal)),
        order == Some(Ordering::Greater), matches!(order, Some(Ordering::Greater | Ordering::Equal)),
    ]
}

#[test]
fn interpreter_comparisons_preserve_integer_precision_and_numeric_order() {
    for (integer, float, order) in cases() {
        for reverse in [false, true] {
            let pair = [Value::from_i64(integer), Value::from_f64(float)];
            let reference = expected(if reverse { order.map(Ordering::reverse) } else { order });
            for (operator, wanted) in operators().into_iter().zip(reference) {
                let mut locals = [pair[usize::from(reverse)], pair[usize::from(!reverse)], Value::from_bool(false)];
                assert!(compare::handle(operator, &mut locals).is_some());
                assert_eq!(locals[2], Value::from_bool(wanted), "{integer} vs {float:?}, reverse={reverse}: {operator:?}");
            }
        }
    }
}

#[test]
fn native_polymorphic_comparisons_match_the_interpreter_for_every_operator() {
    for operator in operators() {
        let bytecode = vec![
            OpCode::GetVar { dst: 0, idx: 23 }, OpCode::GetVar { dst: 1, idx: 24 },
            operator, OpCode::Return { src: 2 },
        ];
        let spans = vec![Default::default(); bytecode.len()];
        let chunk = Arc::new(Chunk::new(bytecode, spans, false, 3, "mixed_numeric_comparison".into(), 0));
        let vm = Arc::new(VM::new());
        for (integer, float, order) in cases() {
            for reverse in [false, true] {
                let pair = [Value::from_i64(integer), Value::from_f64(float)];
                vm.set_global(23, pair[usize::from(reverse)]);
                vm.set_global(24, pair[usize::from(!reverse)]);
                let context = SharedContext {
                    constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None,
                };
                let result = vm.run(Arc::clone(&chunk), context, &[]).unwrap();
                let index = operators().iter().position(|candidate| std::mem::discriminant(candidate) == std::mem::discriminant(&operator)).unwrap();
                let reference = expected(if reverse { order.map(Ordering::reverse) } else { order })[index];
                assert_eq!(result, Value::from_bool(reference), "{integer} vs {float:?}, reverse={reverse}: {operator:?}");
                assert!(!chunk.jit_ptr.load(AtomicOrdering::Acquire).is_null());
                assert_eq!(vm.error_count.load(AtomicOrdering::Acquire), 0);
            }
        }
    }
}

#[test]
fn typed_and_dynamic_xcx_comparisons_match_in_all_execution_modes() {
    let directory = ArtifactDirectory::new("mixed_numeric_comparisons");
    let finite_cases: Vec<_> = cases().into_iter().filter(|(_, float, _)| float.is_finite()).collect();
    let samples: Vec<_> = finite_cases.iter().map(|(integer, float, _)| {
        serde_json::json!({"integer": integer, "float": float})
    }).collect();
    std::fs::write(directory.join("cases.json"), serde_json::to_vec(&samples).unwrap()).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/mixed_numeric_comparisons.xcx");
    let source = std::fs::read_to_string(fixture).unwrap();
    let local_fixture = directory.join("comparisons.xcx");
    std::fs::write(&local_fixture, source).unwrap();
    let reference: Vec<_> = finite_cases.iter().map(|(_, _, order)| {
        let forward = expected(*order).map(|value| value.to_string()).join("|");
        let reverse = expected(order.map(Ordering::reverse)).map(|value| value.to_string()).join("|");
        format!("{forward};{reverse};{forward};{reverse}")
    }).collect();
    for flags in [
        vec!["--threshold=1"], vec!["--no-jit"],
        vec!["--threshold=1", "--no-inline"], vec!["--no-jit", "--no-inline"],
    ] {
        let output = common::run_file(&local_fixture, &flags);
        assert_eq!(output.code, Some(0), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        assert!(output.stderr.is_empty(), "{flags:?}: {}", output.stderr);
        assert_eq!(output.stdout.lines().collect::<Vec<_>>(), reference, "{flags:?}");
    }
    directory.complete();
}
