use crate::vm::opcode::{MethodKind, OpCode};

pub fn chunk_touches_executor_stack(bytecode: &[OpCode], self_func_idx: u32) -> bool {
    for op in bytecode {
        match op {
            OpCode::Call { func_idx, .. } => {
                if *func_idx != self_func_idx {
                    return true;
                }
            }
            OpCode::TableIter { .. } => return true,
            OpCode::MethodCall { kind, .. } => {
                if matches!(kind, MethodKind::Next | MethodKind::Run) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}
