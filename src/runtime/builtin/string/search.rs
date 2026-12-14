use std::sync::Arc;
use crate::vm::object::StringObj;
use crate::vm::core::vm::OpResult;
use crate::vm::core::executor::Executor;
use crate::vm::opcode::MethodKind;
use crate::vm::value::Value;

pub(crate) fn search_index(haystack: &[u8], needle: &[u8], reverse: bool) -> i64 {
    let haystack = String::from_utf8_lossy(haystack);
    let needle = String::from_utf8_lossy(needle);
    let offset = if reverse { haystack.rfind(needle.as_ref()) } else { haystack.find(needle.as_ref()) };
    offset.map_or(-1, |offset| haystack[..offset].chars().count() as i64)
}

impl Executor {
    pub fn handle_string_search<'a>(
        &mut self,
        dst: u8,
        s: &[u8],
        kind: MethodKind,
        args: &[Value],
        ip: usize,
        locals: &mut [Value],
    ) -> OpResult {
        match kind {
            MethodKind::IndexOf | MethodKind::LastIndexOf => {
                let index = args.first().filter(|value| value.is_string()).map_or(-1, |value| {
                    search_index(s, &value.as_string(), kind == MethodKind::LastIndexOf)
                });
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = Value::from_i64(index);
            }
            MethodKind::Replace => {
                if args.len() != 2 { return OpResult::Halt; }
                let from = args[0].as_string();
                let to   = args[1].as_string();
                if from.is_empty() {
                    return self.raise_runtime_error("R307: .replace() called with empty 'from'".to_string(), ip);
                }
                let s_str = String::from_utf8_lossy(&s);
                let from_str = String::from_utf8_lossy(&from);
                let to_str = String::from_utf8_lossy(&to);
                let res_str = s_str.replace(from_str.as_ref(), to_str.as_ref());
                let res = Value::from_string(Arc::new(StringObj::new(res_str.into_bytes())));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::StartsWith => {
                if args.is_empty() { return OpResult::Halt; }
                let prefix = args[0].as_string();
                let res = Value::from_bool(s.starts_with(&prefix));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::EndsWith => {
                if args.is_empty() { return OpResult::Halt; }
                let suffix = args[0].as_string();
                let res = Value::from_bool(s.ends_with(&suffix));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            _ => return OpResult::Halt,
        }
        OpResult::Continue
    }
}
