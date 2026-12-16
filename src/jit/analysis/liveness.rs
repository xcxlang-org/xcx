use std::collections::VecDeque;

use crate::vm::opcode::OpCode;

pub fn analyze_live_locals(bytecode: &[OpCode]) -> Vec<[u64; 4]> {
    let mut reads = vec![[0; 4]; bytecode.len()];
    let mut writes = vec![[0; 4]; bytecode.len()];
    let mut successors = vec![[None; 2]; bytecode.len()];
    let mut predecessors = vec![Vec::new(); bytecode.len() + 1];
    let mut sources = Vec::new();
    for (ip, op) in bytecode.iter().enumerate() {
        op.src_regs(&mut sources);
        match *op {
            OpCode::StrAppendLocal { local_idx, .. } => sources.push(local_idx),
            OpCode::DecLocal { reg } => sources.push(reg),
            OpCode::JsonInjectLocal { table_reg, .. } => sources.push(table_reg),
            OpCode::StoreWrite { base, .. } | OpCode::StoreAppend { base, .. }
            | OpCode::StoreZip { base, .. } | OpCode::StoreUnzip { base, .. } => {
                sources.push(base + 1);
            }
            OpCode::SetRange { has_step, .. } => sources.push(has_step),
            _ => {}
        }
        for reg in sources.drain(..) {
            reads[ip][reg as usize / 64] |= 1_u64 << (reg % 64);
        }
        if let Some(reg) = op.dst_reg() {
            writes[ip][reg as usize / 64] |= 1_u64 << (reg % 64);
        }
        let extra = match *op {
            OpCode::StrAppendLocal { local_idx, .. } => [Some(local_idx), None, None],
            OpCode::DecLocal { reg } | OpCode::LoopPrev { reg, .. }
            | OpCode::DecVarLoopPrev { reg, .. } => [Some(reg), None, None],
            OpCode::IncLocalLoopNext { inc_reg, .. } => [Some(inc_reg), None, None],
            OpCode::DecLocalLoopPrev { dec_reg, reg, .. } => [Some(dec_reg), Some(reg), None],
            OpCode::TableIter { idx_reg, row_reg, .. } => {
                [Some(idx_reg), Some(row_reg), None]
            }
            _ => [None; 3],
        };
        for reg in extra.into_iter().flatten() {
            writes[ip][reg as usize / 64] |= 1_u64 << (reg % 64);
        }
        if let Some(target) = op.jump_target() {
            successors[ip][0] = Some(target as usize);
            if !op.is_unconditional_jump() {
                successors[ip][1] = Some(ip + 1);
            }
        } else if !op.is_return() && !matches!(op,
            OpCode::Halt | OpCode::HaltError { .. } | OpCode::HaltFatal { .. }
                | OpCode::HaltTerminate)
        {
            successors[ip][0] = Some(ip + 1);
        }
        for next in successors[ip].into_iter().flatten() {
            predecessors[next].push(ip);
        }
    }

    let mut live = vec![[0; 4]; bytecode.len() + 1];
    let mut pending: VecDeque<_> = (0..bytecode.len()).rev().collect();
    let mut queued = vec![true; bytecode.len()];
    while let Some(ip) = pending.pop_front() {
        queued[ip] = false;
        let mut next = [0; 4];
        for successor in successors[ip].into_iter().flatten() {
            for word in 0..4 {
                next[word] |= live[successor][word];
            }
        }
        for word in 0..4 {
            next[word] = reads[ip][word] | (next[word] & !writes[ip][word]);
        }
        if next == live[ip] {
            continue;
        }
        live[ip] = next;
        for &previous in &predecessors[ip] {
            if !queued[previous] {
                queued[previous] = true;
                pending.push_back(previous);
            }
        }
    }
    live
}
