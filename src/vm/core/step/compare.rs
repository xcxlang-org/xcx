use std::cmp::Ordering;
use crate::vm::value::{Value, comparison, tag::TAG_INT};
use crate::vm::opcode::OpCode;
use crate::vm::core::vm::OpResult;

pub fn handle(op: OpCode, locals: &mut [Value]) -> Option<OpResult> {
    match op {
        OpCode::Equal { dst, src1, src2 } => {
            let v1 = locals[src1 as usize];
            let v2 = locals[src2 as usize];
            let res = Value::from_bool(if v1.tag == TAG_INT && v2.tag == TAG_INT {
                v1.bits == v2.bits
            } else {
                comparison::equal(v1, v2)
            });
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        }
        OpCode::NotEqual { dst, src1, src2 } => {
            let v1 = locals[src1 as usize];
            let v2 = locals[src2 as usize];
            let res = Value::from_bool(if v1.tag == TAG_INT && v2.tag == TAG_INT {
                v1.bits != v2.bits
            } else {
                !comparison::equal(v1, v2)
            });
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        }
        OpCode::Greater { dst, src1, src2 } => {
            let a = locals[src1 as usize];
            let b = locals[src2 as usize];
            let res = Value::from_bool(match int_pair(a, b) {
                Some((x, y)) => x > y,
                None => comparison::partial_cmp(a, b) == Some(Ordering::Greater),
            });
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        }
        OpCode::Less { dst, src1, src2 } => {
            let a = locals[src1 as usize];
            let b = locals[src2 as usize];
            let res = Value::from_bool(match int_pair(a, b) {
                Some((x, y)) => x < y,
                None => comparison::partial_cmp(a, b) == Some(Ordering::Less),
            });
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        }
        OpCode::GreaterEqual { dst, src1, src2 } => {
            let a = locals[src1 as usize];
            let b = locals[src2 as usize];
            let res = Value::from_bool(match int_pair(a, b) {
                Some((x, y)) => x >= y,
                None => matches!(comparison::partial_cmp(a, b), Some(Ordering::Greater | Ordering::Equal)),
            });
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        }
        OpCode::LessEqual { dst, src1, src2 } => {
            let a = locals[src1 as usize];
            let b = locals[src2 as usize];
            let res = Value::from_bool(match int_pair(a, b) {
                Some((x, y)) => x <= y,
                None => matches!(comparison::partial_cmp(a, b), Some(Ordering::Less | Ordering::Equal)),
            });
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        }
        _ => return None,
    }
    Some(OpResult::Continue)
}

#[inline(always)]
fn int_pair(a: Value, b: Value) -> Option<(i64, i64)> {
    if a.tag == TAG_INT && b.tag == TAG_INT {
        Some((a.bits as i64, b.bits as i64))
    } else {
        None
    }
}
