use std::collections::VecDeque;

use crate::vm::opcode::{OpCode, TypeTag};
use crate::vm::value::Value;

use super::scalars::scalar_writes;

pub fn analyze_scalar_lifetimes(
    bytecode: &[OpCode],
    constants: &[Value],
    arity: usize,
    types: &[[TypeTag; 256]],
) -> Vec<[u64; 4]> {
    let mut entry = [u64::MAX; 4];
    for reg in 0..arity.min(256) {
        entry[reg / 64] &= !(1_u64 << (reg % 64));
    }
    let mut states = vec![None; bytecode.len() + 1];
    states[0] = Some(entry);
    let mut queued = vec![false; states.len()];
    let mut work = VecDeque::from([0]);
    queued[0] = true;
    let mut lifetimes = vec![[0; 4]; states.len()];

    while let Some(ip) = work.pop_front() {
        queued[ip] = false;
        let before = states[ip].expect("reachable scalar state");
        lifetimes[ip] = before;
        let Some(&op) = bytecode.get(ip) else { continue };
        let mut after = before;
        for (reg, scalar) in scalar_writes(op, constants, types.get(ip), |reg| {
            before[reg as usize / 64] & (1_u64 << (reg % 64)) != 0
        }) {
            if let Some(reg) = reg {
                let mask = 1_u64 << (reg % 64);
                if scalar {
                    after[reg as usize / 64] |= mask;
                } else {
                    after[reg as usize / 64] &= !mask;
                }
            }
        }
        for word in 0..4 {
            lifetimes[ip][word] &= after[word];
        }
        let mut successors = [None, None];
        if let Some(target) = op.jump_target() {
            successors[0] = Some(target as usize);
            if !op.is_unconditional_jump() {
                successors[1] = Some(ip + 1);
            }
        } else if !op.is_return() && !matches!(op,
            OpCode::Halt | OpCode::HaltError { .. } | OpCode::HaltFatal { .. }
                | OpCode::HaltTerminate)
        {
            successors[0] = Some(ip + 1);
        }
        for successor in successors.into_iter().flatten().filter(|&ip| ip <= bytecode.len()) {
            let changed = if let Some(current) = &mut states[successor] {
                let before = *current;
                for word in 0..4 {
                    current[word] &= after[word];
                }
                *current != before
            } else {
                states[successor] = Some(after);
                true
            };
            if changed && !queued[successor] {
                queued[successor] = true;
                work.push_back(successor);
            }
        }
    }
    lifetimes
}
