use crate::vm::opcode::OpCode;
use std::collections::{BTreeSet, HashSet};

pub fn analyze_chunk_globals(bytecode: &[OpCode]) -> Vec<u32> {
    analyze_globals_iter(bytecode.iter().cloned())
}

fn analyze_globals_iter<I>(bytecode: I) -> Vec<u32>
where
    I: IntoIterator<Item = OpCode>,
{
    // BTreeSet: the preload order must be process-independent (regalloc is order-sensitive).
    let mut used = BTreeSet::new();
    for op in bytecode {
        match op {
            OpCode::GetVar { idx, .. } |
            OpCode::SetVar { idx, .. } |
            OpCode::IncVar { idx } |
            OpCode::JsonBind { idx, .. } |
            OpCode::JsonInject { table_idx: idx, .. } |
            OpCode::IncVarLoopNext { g_idx: idx, .. } => {
                used.insert(idx);
            }
            _ => {}
        }
    }
    used.into_iter().collect()
}


pub fn analyze_global_int_regs(bytecode: &[OpCode], constants: &[crate::vm::value::Value]) -> HashSet<u32> {
    let mut global_ints = HashSet::new();
    let mut global_non_ints = HashSet::new();
    let mut reg_is_int = [false; 256];

    for op in bytecode {
        match op {
            OpCode::LoadConst { dst, idx } => {
                if let Some(val) = constants.get(*idx as usize) {
                    reg_is_int[*dst as usize] = val.is_int();
                } else {
                    reg_is_int[*dst as usize] = false;
                }
            }
            OpCode::Move { dst, src } => {
                reg_is_int[*dst as usize] = reg_is_int[*src as usize];
            }
            OpCode::Add { dst, src1, src2 } | OpCode::Sub { dst, src1, src2 } |
            OpCode::Mul { dst, src1, src2 } | OpCode::Div { dst, src1, src2 } |
            OpCode::Mod { dst, src1, src2 } => {
                if reg_is_int[*src1 as usize] && reg_is_int[*src2 as usize] {
                    reg_is_int[*dst as usize] = true;
                } else {
                    reg_is_int[*dst as usize] = false;
                }
            }
            OpCode::CastInt { dst, src: _ } => {
                reg_is_int[*dst as usize] = true;
            }
            OpCode::Neg { dst, src } => {
                reg_is_int[*dst as usize] = reg_is_int[*src as usize];
            }
            OpCode::RandomInt { dst, .. } => {
                reg_is_int[*dst as usize] = true;
            }
            OpCode::IncLocal { reg } => {
                reg_is_int[*reg as usize] = true;
            }
            OpCode::SetVar { idx, src } => {
                if reg_is_int[*src as usize] {
                    if !global_non_ints.contains(idx) {
                        global_ints.insert(*idx);
                    }
                } else {
                    global_ints.remove(idx);
                    global_non_ints.insert(*idx);
                }
            }
            OpCode::GetVar { dst, idx } => {
                reg_is_int[*dst as usize] = global_ints.contains(idx);
            }
            OpCode::IncVar { idx } => {
                if !global_non_ints.contains(idx) {
                    global_ints.insert(*idx);
                }
            }


            OpCode::Equal { dst, .. } | OpCode::NotEqual { dst, .. } |
            OpCode::Greater { dst, .. } | OpCode::Less { dst, .. } |
            OpCode::GreaterEqual { dst, .. } | OpCode::LessEqual { dst, .. } |
            OpCode::And { dst, .. } | OpCode::Or { dst, .. } | OpCode::Not { dst, .. } |
            OpCode::Has { dst, .. } | OpCode::Input { dst, .. } |
            OpCode::TerminalExit { dst } | OpCode::TerminalRun { dst, .. } |
            OpCode::TerminalClear { dst } | OpCode::TerminalRaw { dst } |
            OpCode::TerminalNormal { dst } | OpCode::TerminalCursor { dst, .. } |
            OpCode::TerminalMove { dst, .. } | OpCode::TerminalWrite { dst, .. } |
            OpCode::InputKey { dst } | OpCode::InputKeyWait { dst } | OpCode::InputReady { dst } |
            OpCode::Call { dst, .. } |
            OpCode::ArrayInit { dst, .. } | OpCode::BoolArrayInit { dst } | OpCode::SetInit { dst, .. } |
            OpCode::MapInit { dst, .. } | OpCode::TableInit { dst, .. } |
            OpCode::JsonParse { dst, .. } | OpCode::DateNow { dst } | OpCode::DateFromString { dst, .. } |
            OpCode::MailTemplate { dst, .. } |
            OpCode::MailInit { dst, .. } |
            OpCode::MailSend { dst, .. } |
            OpCode::MethodCall { dst, .. } | OpCode::MethodCallCustom { dst, .. } |
            OpCode::SetUnion { dst, .. } | OpCode::SetIntersection { dst, .. } |
            OpCode::SetDifference { dst, .. } | OpCode::SetSymDifference { dst, .. } |
            OpCode::RandomChoice { dst, .. } | OpCode::IntConcat { dst, .. } |
            OpCode::SetRange { dst, .. } | OpCode::RandomFloat { dst, .. } |
            OpCode::StoreWrite { dst, .. } | OpCode::StoreRead { dst, .. } |
            OpCode::StoreAppend { dst, .. } | OpCode::StoreExists { dst, .. } |
            OpCode::StoreDelete { dst, .. } | OpCode::StoreList { dst, .. } |
            OpCode::StoreIsDir { dst, .. } | OpCode::StoreSize { dst, .. } |
            OpCode::StoreMkdir { dst, .. } | OpCode::StoreGlob { dst, .. } |
            OpCode::StoreZip { dst, .. } | OpCode::StoreZipFiles { dst, .. } | OpCode::StoreUnzip { dst, .. } |
            OpCode::JsonBindLocal { dst, .. } | OpCode::JsonInjectLocal { table_reg: dst, .. } |
            OpCode::FiberCreate { dst, .. } | OpCode::YieldWithTarget { dst, .. } |
            OpCode::HttpCall { dst, .. } | OpCode::HttpRequest { dst, .. } |
            OpCode::HttpRespond { dst, .. } | OpCode::EnvGet { dst, .. } |
            OpCode::EnvArgs { dst } | OpCode::CryptoHash { dst, .. } |
            OpCode::CryptoVerify { dst, .. } | OpCode::CryptoToken { dst, .. } |
            OpCode::CastFloat { dst, .. } | OpCode::CastString { dst, .. } |
            OpCode::CastBool { dst, .. } | OpCode::Typeof { dst, .. } |
            OpCode::GetIndex { dst, .. } | OpCode::GetMember { dst, .. } |
            OpCode::RowGet { dst, .. } => {
                reg_is_int[*dst as usize] = false;
            }

            _ => {}
        }
    }
    global_ints
}


fn own_global_slot_writes(bytecode: &[OpCode]) -> HashSet<u32> {
    let mut writes = HashSet::new();
    for op in bytecode {
        match *op {
            OpCode::SetVar { idx, .. }
            | OpCode::IncVar { idx }
            | OpCode::DecVar { idx }
            | OpCode::IncVarLoopNext { g_idx: idx, .. }
            | OpCode::DecVarLoopPrev { g_idx: idx, .. }
            | OpCode::StrAppendVar { var_idx: idx, .. }
            | OpCode::JsonBind { idx, .. }
            | OpCode::JsonInject { table_idx: idx, .. } => {
                writes.insert(idx);
            }
            _ => {}
        }
    }
    writes
}

fn direct_call_targets(bytecode: &[OpCode]) -> Vec<u32> {
    let mut targets = Vec::new();
    for op in bytecode {
        if let OpCode::Call { func_idx, .. } = *op {
            targets.push(func_idx);
        }
    }
    targets
}


pub fn analyze_global_slot_writes(functions: &[std::sync::Arc<crate::vm::opcode::Chunk>]) -> Vec<HashSet<u32>> {
    let n = functions.len();
    let edges: Vec<Vec<u32>> = functions.iter().map(|f| direct_call_targets(&f.bytecode)).collect();
    let mut writes: Vec<HashSet<u32>> = functions.iter().map(|f| own_global_slot_writes(&f.bytecode)).collect();

    let mut changed = true;
    while changed {
        changed = false;
        for f in 0..n {
            let mut merged = writes[f].clone();
            for &callee in &edges[f] {
                if (callee as usize) < n {
                    merged.extend(writes[callee as usize].iter().copied());
                }
            }
            if merged != writes[f] {
                writes[f] = merged;
                changed = true;
            }
        }
    }
    writes
}

pub fn analyze_global_slot_accesses(
    functions: &[std::sync::Arc<crate::vm::opcode::Chunk>],
) -> Vec<Option<HashSet<u32>>> {
    let edges: Vec<_> = functions.iter().map(|f| direct_call_targets(&f.bytecode)).collect();
    let mut accesses: Vec<_> = functions.iter().map(|f| {
        let mut slots = HashSet::new();
        for op in f.bytecode.iter() {
            match *op {
                OpCode::GetVar { idx, .. }
                | OpCode::SetVar { idx, .. }
                | OpCode::IncVar { idx }
                | OpCode::DecVar { idx }
                | OpCode::IncVarLoopNext { g_idx: idx, .. }
                | OpCode::DecVarLoopPrev { g_idx: idx, .. } => {
                    slots.insert(idx);
                }
                OpCode::LoadConst { .. } | OpCode::Move { .. }
                | OpCode::Add { .. } | OpCode::Sub { .. } | OpCode::Mul { .. }
                | OpCode::Div { .. } | OpCode::Mod { .. } | OpCode::Pow { .. }
                | OpCode::Neg { .. } | OpCode::Not { .. }
                | OpCode::And { .. } | OpCode::Or { .. }
                | OpCode::Equal { .. } | OpCode::NotEqual { .. }
                | OpCode::Less { .. } | OpCode::LessEqual { .. }
                | OpCode::Greater { .. } | OpCode::GreaterEqual { .. }
                | OpCode::CastInt { .. } | OpCode::CastFloat { .. }
                | OpCode::CastString { .. } | OpCode::CastBool { .. }
                | OpCode::IncLocal { .. } | OpCode::DecLocal { .. }
                | OpCode::LoopNext { .. } | OpCode::LoopPrev { .. }
                | OpCode::IncLocalLoopNext { .. } | OpCode::DecLocalLoopPrev { .. }
                | OpCode::Jump { .. } | OpCode::JumpIfTrue { .. } | OpCode::JumpIfFalse { .. }
                | OpCode::Call { .. } | OpCode::Return { .. } | OpCode::ReturnVoid => {}
                _ => return None,
            }
        }
        Some(slots)
    }).collect();

    loop {
        let mut changed = false;
        for f in 0..functions.len() {
            let Some(mut merged) = accesses[f].clone() else { continue; };
            let mut opaque = false;
            for &callee in &edges[f] {
                match accesses.get(callee as usize).and_then(Option::as_ref) {
                    Some(slots) => merged.extend(slots.iter().copied()),
                    None => {
                        opaque = true;
                        break;
                    }
                }
            }
            let next = if opaque { None } else { Some(merged) };
            if next != accesses[f] {
                accesses[f] = next;
                changed = true;
            }
        }
        if !changed {
            return accesses;
        }
    }
}
