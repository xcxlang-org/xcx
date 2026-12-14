use crate::vm::opcode::{OpCode, TypeTag, MethodKind};
use std::collections::HashSet;

pub fn analyze_heap_capable_regs(
    bytecode: &[OpCode],
    arity: usize,
    global_ints: &HashSet<u32>,
    constants: &[crate::vm::value::Value],
    types: &[[TypeTag; 256]],
) -> Vec<[u64; 4]> {
    analyze_maybe_ptr_regs(bytecode, global_ints, constants, arity, types)
}

#[inline(always)]
fn get_ptr_bit(st: &[u64; 4], reg: u8) -> bool {
    (st[(reg / 64) as usize] & (1u64 << (reg % 64))) != 0
}

#[inline(always)]
fn set_ptr_bit(st: &mut [u64; 4], reg: u8, val: bool) {
    let word = &mut st[(reg / 64) as usize];
    let mask = 1u64 << (reg % 64);
    if val {
        *word |= mask;
    } else {
        *word &= !mask;
    }
}


pub fn analyze_maybe_ptr_regs(
    bytecode: &[OpCode],
    global_ints: &HashSet<u32>,
    constants: &[crate::vm::value::Value],
    arity: usize,
    types: &[[TypeTag; 256]],
) -> Vec<[u64; 4]> {
    let n = bytecode.len();
    let mut state = vec![[0u64; 4]; n];
    let mut in_queue = vec![false; n];

    let mut visited = vec![false; n];
    let mut queue = std::collections::VecDeque::new();

    if n > 0 {
        for r in 0..arity.min(256) {
            state[0][(r / 64) as usize] |= 1u64 << (r % 64);
        }
        queue.push_back(0);
        in_queue[0] = true;
    }

    while let Some(ip) = queue.pop_front() {
        in_queue[ip] = false;
        let op = bytecode[ip];
        let mut next_state = state[ip];

        match op {
            OpCode::Move { dst, src } => {
                let val = get_ptr_bit(&next_state, src);
                set_ptr_bit(&mut next_state, dst, val);
            }
            OpCode::LoadConst { dst, idx } => {
                let is_ptr = if let Some(val) = constants.get(idx as usize) {
                    val.is_ptr()
                } else {
                    true
                };
                set_ptr_bit(&mut next_state, dst, is_ptr);
            }
            OpCode::GetVar { dst, idx } => {
                let is_ptr = !global_ints.contains(&idx);
                set_ptr_bit(&mut next_state, dst, is_ptr);
            }
            OpCode::Add { dst, .. } | OpCode::Sub { dst, .. } |
            OpCode::Mul { dst, .. } | OpCode::Div { dst, .. } |
            OpCode::Mod { dst, .. } | OpCode::Pow { dst, .. } |
            OpCode::Equal { dst, .. } | OpCode::NotEqual { dst, .. } |
            OpCode::Greater { dst, .. } | OpCode::Less { dst, .. } |
            OpCode::GreaterEqual { dst, .. } | OpCode::LessEqual { dst, .. } |
            OpCode::And { dst, .. } | OpCode::Or { dst, .. } |
            OpCode::Not { dst, .. } | OpCode::Has { dst, .. } |
            OpCode::Neg { dst, .. } | OpCode::CastInt { dst, .. } |
            OpCode::CastFloat { dst, .. } | OpCode::CastBool { dst, .. } |
            OpCode::RandomInt { dst, .. } => {
                set_ptr_bit(&mut next_state, dst, false);
            }
            OpCode::IncLocal { reg } | OpCode::DecLocal { reg } |
            OpCode::IncLocalLoopNext { inc_reg: reg, .. } |
            OpCode::DecLocalLoopPrev { dec_reg: reg, .. } => {
                set_ptr_bit(&mut next_state, reg, false);
            }
            OpCode::LoopNext { reg, .. } | OpCode::LoopPrev { reg, .. } => {
                set_ptr_bit(&mut next_state, reg, false);
            }
            OpCode::IncVar { .. } | OpCode::DecVar { .. } => {}
            OpCode::IncVarLoopNext { reg, .. } | OpCode::DecVarLoopPrev { reg, .. } => {
                set_ptr_bit(&mut next_state, reg, false);
            }
            OpCode::ArrayLoopNext { idx_reg, .. } => {
                set_ptr_bit(&mut next_state, idx_reg, false);
            }

            OpCode::MethodCall { dst, kind: MethodKind::Set, base, .. } => {
                let receiver = types.get(ip).map(|row| row[base as usize]);
                set_ptr_bit(&mut next_state, dst, !matches!(receiver,
                    Some(TypeTag::Array | TypeTag::BoolArray | TypeTag::Map)));
            }

            OpCode::MethodCall { dst, kind, base: _, .. }
                if matches!(
                    kind,
                    MethodKind::Contains
                        | MethodKind::IsEmpty
                        | MethodKind::IsDone
                        | MethodKind::Run
                        | MethodKind::StartsWith
                        | MethodKind::EndsWith
                        | MethodKind::Clear
                        | MethodKind::Push
                        | MethodKind::Insert
                        | MethodKind::Delete
                        | MethodKind::Remove
                        | MethodKind::Sort
                        | MethodKind::Reverse
                        | MethodKind::Update
                        | MethodKind::ToInt
                        | MethodKind::IndexOf
                        | MethodKind::LastIndexOf
                        | MethodKind::Year
                        | MethodKind::Month
                        | MethodKind::Day
                        | MethodKind::Hour
                        | MethodKind::Minute
                        | MethodKind::Second
                        | MethodKind::Ms
                ) =>
            {
                set_ptr_bit(&mut next_state, dst, false);
            }

            OpCode::MethodCall { dst, kind: MethodKind::Get, base, arg_count: 1 }
                if matches!(
                    types.get(ip).map(|row| row[base as usize]),
                    Some(TypeTag::BoolArray)
                ) =>
            {
                set_ptr_bit(&mut next_state, dst, false);
            }
            OpCode::GetIndex { dst, container, .. }
                if matches!(
                    types.get(ip).map(|row| row[container as usize]),
                    Some(TypeTag::BoolArray)
                ) =>
            {
                set_ptr_bit(&mut next_state, dst, false);
            }
            OpCode::Input { dst, .. } |
            OpCode::TerminalExit { dst } | OpCode::TerminalRun { dst, .. } |
            OpCode::TerminalClear { dst } | OpCode::TerminalRaw { dst } |
            OpCode::TerminalNormal { dst } | OpCode::TerminalCursor { dst, .. } |
            OpCode::TerminalMove { dst, .. } | OpCode::TerminalWrite { dst, .. } |
            OpCode::InputKey { dst } | OpCode::InputKeyWait { dst } | OpCode::InputReady { dst } |
            OpCode::Call { dst, .. } |
            OpCode::EnvGet { dst, .. } | OpCode::EnvArgs { dst } |
            OpCode::CryptoHash { dst, .. } | OpCode::CryptoVerify { dst, .. } |
            OpCode::CryptoToken { dst, .. } |
            OpCode::CastString { dst, .. } |
            OpCode::ArrayInit { dst, .. } | OpCode::BoolArrayInit { dst } | OpCode::SetInit { dst, .. } |
            OpCode::MapInit { dst, .. } | OpCode::TableInit { dst, .. } |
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
            OpCode::JsonParse { dst, .. } | OpCode::DateNow { dst } | OpCode::DateFromString { dst, .. } |
            OpCode::MailTemplate { dst, .. } |
            OpCode::MailInit { dst, .. } |
            OpCode::MailSend { dst, .. } |
            OpCode::JsonBindLocal { dst, .. } | OpCode::JsonInjectLocal { table_reg: dst, .. } |
            OpCode::FiberCreate { dst, .. } | OpCode::YieldWithTarget { dst, .. } |
            OpCode::HttpCall { dst, .. } | OpCode::HttpRequest { dst, .. } |
            OpCode::HttpRespond { dst, .. } |
            OpCode::DatabaseInit { dst, .. } |
            OpCode::MethodCallNamed { dst, .. } |
            OpCode::Typeof { dst, .. } |
            OpCode::GetIndex { dst, .. } |
            OpCode::GetMember { dst, .. } |
            OpCode::RowGet { dst, .. } => {
                set_ptr_bit(&mut next_state, dst, true);
            }
            OpCode::StrAppendLocal { local_idx, .. } => {
                set_ptr_bit(&mut next_state, local_idx, true);
            }
            OpCode::TableIter { idx_reg, row_reg, .. } => {
                set_ptr_bit(&mut next_state, idx_reg, false);
                set_ptr_bit(&mut next_state, row_reg, true);
            }
            _ => {}
        }


        if let OpCode::PerfMs { dst } | OpCode::PerfUs { dst } | OpCode::PerfNs { dst } = op {
            set_ptr_bit(&mut next_state, dst, false);
        }

        let mut successors = Vec::new();
        match op {
            OpCode::Jump { target } => {
                successors.push(target as usize);
            }
            OpCode::JumpIfFalse { target, .. } | OpCode::JumpIfTrue { target, .. } => {
                successors.push(target as usize);
                successors.push(ip + 1);
            }
            OpCode::LoopNext { target, .. } | OpCode::LoopPrev { target, .. } |
            OpCode::IncLocalLoopNext { target, .. } | OpCode::DecLocalLoopPrev { target, .. } |
            OpCode::IncVarLoopNext { target, .. } | OpCode::DecVarLoopPrev { target, .. } |
            OpCode::ArrayLoopNext { target, .. } | OpCode::TableIter { target, .. } => {
                successors.push(target as usize);
                successors.push(ip + 1);
            }
            OpCode::Return { .. } | OpCode::ReturnVoid | OpCode::Halt => {}
            _ => {
                successors.push(ip + 1);
            }
        }

        for succ in successors {
            if succ < n {
                let mut changed = false;
                let next_u64 = next_state;
                let succ_state = &mut state[succ];
                let diff0 = next_u64[0] & !succ_state[0];
                let diff1 = next_u64[1] & !succ_state[1];
                let diff2 = next_u64[2] & !succ_state[2];
                let diff3 = next_u64[3] & !succ_state[3];
                if (diff0 | diff1 | diff2 | diff3) != 0 {
                    succ_state[0] |= next_u64[0];
                    succ_state[1] |= next_u64[1];
                    succ_state[2] |= next_u64[2];
                    succ_state[3] |= next_u64[3];
                    changed = true;
                }
                let first_visit = !visited[succ];
                if first_visit {
                    visited[succ] = true;
                }
                if (changed || first_visit) && !in_queue[succ] {
                    queue.push_back(succ);
                    in_queue[succ] = true;
                }
            }
        }
    }

    state
}
