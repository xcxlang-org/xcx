use std::cmp::Ordering;

use super::{Value, TAG_FLOAT, TAG_INT};

#[inline]
pub fn equal(left: Value, right: Value) -> bool {
    match (left.tag, right.tag) {
        (TAG_INT, TAG_FLOAT) => compare_integer_float(left.as_i64(), right.as_f64()) == Some(Ordering::Equal),
        (TAG_FLOAT, TAG_INT) => compare_integer_float(right.as_i64(), left.as_f64()) == Some(Ordering::Equal),
        _ => left == right,
    }
}

#[inline]
pub fn partial_cmp(left: Value, right: Value) -> Option<Ordering> {
    match (left.tag, right.tag) {
        (TAG_INT, TAG_FLOAT) => compare_integer_float(left.as_i64(), right.as_f64()),
        (TAG_FLOAT, TAG_INT) => compare_integer_float(right.as_i64(), left.as_f64()).map(Ordering::reverse),
        _ => left.partial_cmp(&right),
    }
}

fn compare_integer_float(integer: i64, float: f64) -> Option<Ordering> {
    const I64_EXCLUSIVE_UPPER_BOUND: f64 = 9223372036854775808.0;

    if float.is_nan() {
        return None;
    }
    if float < -I64_EXCLUSIVE_UPPER_BOUND {
        return Some(Ordering::Greater);
    }
    if float >= I64_EXCLUSIVE_UPPER_BOUND {
        return Some(Ordering::Less);
    }
    let truncated = float as i64;
    match integer.cmp(&truncated) {
        Ordering::Equal => (truncated as f64).partial_cmp(&float),
        ordering => Some(ordering),
    }
}
