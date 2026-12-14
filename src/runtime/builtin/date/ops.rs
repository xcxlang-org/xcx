use std::sync::Arc;
use crate::vm::object::StringObj;

use crate::vm::core::vm::{VM, OpResult};
use crate::vm::core::executor::Executor;
use crate::vm::opcode::MethodKind;
use crate::vm::value::Value;

impl Executor {
    pub fn handle_date_method(
        &mut self,
        dst: u8,
        ts: i64,
        kind: MethodKind,
        _args: &[Value],
        _names: Option<&[String]>,
        ip: usize,
        locals: &mut [Value],
        _vm_arc: &Arc<VM>,
    ) -> OpResult {
        use chrono::{Datelike, Timelike};
        let dt = chrono::DateTime::from_timestamp_millis(ts).unwrap().with_timezone(&chrono::Local);
        match kind {
            MethodKind::Year => {
                let res = Value::from_i64(dt.year() as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Month => {
                let res = Value::from_i64(dt.month() as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Day => {
                let res = Value::from_i64(dt.day() as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Hour => {
                let res = Value::from_i64(dt.hour() as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Minute => {
                let res = Value::from_i64(dt.minute() as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Second => {
                let res = Value::from_i64(dt.second() as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Ms => {
                let res = Value::from_i64(dt.timestamp_subsec_millis() as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Format => {
                let tokens = [
                    ("YYYY", "%Y"),
                    ("MM", "%m"),
                    ("DD", "%d"),
                    ("HH", "%H"),
                    ("mm", "%M"),
                    ("ss", "%S"),
                    ("SSS", "%3f"),
                    ("ms", "%3f"),
                    ("M", "%-m"),
                    ("D", "%-d"),
                ];

                let result = if !_args.is_empty() && _args[0].is_string() {
                    let fmt_str = _args[0].as_string_lossy();
                    let mut res = String::new();
                    let mut remaining = fmt_str.as_str();
                    while !remaining.is_empty() {
                        let mut matched = false;
                        for (xcx_tok, chrono_tok) in tokens.iter() {
                            if remaining.starts_with(xcx_tok) {
                                res.push_str(chrono_tok);
                                remaining = &remaining[xcx_tok.len()..];
                                matched = true;
                                break;
                            }
                        }
                        if !matched {
                            let ch = remaining.chars().next().unwrap();
                            if ch == '%' {
                                res.push_str("%%");
                            } else {
                                res.push(ch);
                            }
                            remaining = &remaining[ch.len_utf8()..];
                        }
                    }
                    res
                } else {

                    "%Y-%m-%d %H:%M:%S".to_string()
                };

                let formatted = dt.format(&result).to_string();
                let res = Value::from_string(Arc::new(StringObj::new(formatted.into_bytes())));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::ToStr => {
                let res = Value::from_string(Arc::new(StringObj::new(dt.format("%Y-%m-%d %H:%M:%S").to_string().into_bytes())));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            _ => {
                return self.raise_runtime_error(format!("Method {:?} not supported for Date", kind), ip);
            }
        }
        OpResult::Continue
    }
}


pub(crate) fn parse_format_to_chrono(fmt: &str) -> String {
    fmt.replace("YYYY", "%Y").replace("MM", "%m").replace("DD", "%d")
        .replace("M", "%-m").replace("D", "%-d")
}


pub fn date_string_to_millis(s: &str, fmt: Option<&str>) -> Option<i64> {
    let date = match fmt {
        Some(f) => chrono::NaiveDate::parse_from_str(s, &parse_format_to_chrono(f)),
        None => chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d"),
    }
    .ok()?;
    let naive = date.and_hms_opt(0, 0, 0)?;

    match chrono::TimeZone::from_local_datetime(&chrono::Local, &naive) {
        chrono::LocalResult::Single(dt) => Some(dt.timestamp_millis()),
        _ => Some(naive.and_utc().timestamp_millis()),
    }
}

pub fn date_diff_days(end_ms: i64, start_ms: i64) -> i64 {
    use chrono::TimeZone;
    let end = chrono::Local.timestamp_millis_opt(end_ms).unwrap().date_naive();
    let start = chrono::Local.timestamp_millis_opt(start_ms).unwrap().date_naive();
    (end - start).num_days()
}


pub fn date_add_days(ts_ms: i64, days: i64) -> i64 {
    use chrono::{NaiveDateTime, TimeDelta, TimeZone};
    let dt = chrono::Local.timestamp_millis_opt(ts_ms).unwrap();
    // NaiveDateTime spans ±262142 years; clamping keeps TimeDelta and every add in range.
    let clamped = days.clamp(-100_000_000, 100_000_000);
    let delta = TimeDelta::try_days(clamped);
    let bound = if clamped > 0 { NaiveDateTime::MAX } else { NaiveDateTime::MIN };
    let shift = |base: NaiveDateTime| -> NaiveDateTime {
        match delta {
            Some(d) => base.checked_add_signed(d).unwrap_or(bound),
            None => bound,
        }
    };
    let shifted = shift(dt.naive_local());
    match chrono::TimeZone::from_local_datetime(&chrono::Local, &shifted) {
        chrono::LocalResult::Single(resolved) => resolved.timestamp_millis(),

        chrono::LocalResult::None => shift(dt.naive_utc()).and_utc().timestamp_millis(),
        chrono::LocalResult::Ambiguous(earlier, _) => earlier.timestamp_millis(),
    }
}
