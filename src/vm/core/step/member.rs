use std::sync::Arc;

use crate::vm::value::Value;
use crate::vm::opcode::OpCode;
use crate::vm::core::vm::{VM, OpResult};
use crate::vm::core::executor::Executor;

pub fn handle(
    exec: &mut Executor,
    op: OpCode,
    locals: &mut [Value],
    _vm_arc: &Arc<VM>,
    ip: usize,
) -> Option<OpResult> {
    match op {
        OpCode::GetMember { dst, container, name_idx } => {
            let c = locals[container as usize];
            let name = exec.const_string(name_idx);
            match crate::vm::core::runtime_ops::RuntimeOps::get_member(c, name.as_str()) {
                Ok(res) => {
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = res;
                }
                Err(()) => {
                    return Some(exec.raise_runtime_error(
                        format!("R308: '.{}' does not exist on a json scalar value", name.as_str()),
                        ip,
                    ));
                }
            }
        }
        OpCode::SetMember { container, name_idx, src } => {
            let c = locals[container as usize];
            let name = exec.const_string(name_idx);
            let val = locals[src as usize];
            crate::vm::core::runtime_ops::RuntimeOps::set_member(c, name.as_str(), val);
        }
        OpCode::StrAppendMember { container, name_idx, src } => {
            let c = locals[container as usize];
            let name = exec.const_string(name_idx);
            let val = locals[src as usize];
            crate::vm::core::runtime_ops::RuntimeOps::str_append_member(c, name.as_str(), val);
        }
        _ => return None,
    }
    Some(OpResult::Continue)
}
