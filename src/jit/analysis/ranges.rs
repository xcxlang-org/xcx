use std::collections::{BTreeMap, VecDeque};

use crate::vm::opcode::{OpCode, TypeTag};
use crate::vm::value::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
struct IntRange {
    min: i64,
    max: i64,
}

impl IntRange {
    const UNKNOWN: Self = Self { min: i64::MIN, max: i64::MAX };

    fn constant(value: i64) -> Self {
        Self { min: value, max: value }
    }

    fn binary(self, other: Self, op: fn(i128, i128) -> i128) -> Self {
        let values = [
            op(self.min as i128, other.min as i128),
            op(self.min as i128, other.max as i128),
            op(self.max as i128, other.min as i128),
            op(self.max as i128, other.max as i128),
        ];
        match (
            i64::try_from(*values.iter().min().unwrap()),
            i64::try_from(*values.iter().max().unwrap()),
        ) {
            (Ok(min), Ok(max)) => Self { min, max },
            _ => Self::UNKNOWN,
        }
    }

    fn join(self, other: Self, widen: bool) -> Self {
        Self {
            min: if widen && other.min < self.min { i64::MIN } else { self.min.min(other.min) },
            max: if widen && other.max > self.max { i64::MAX } else { self.max.max(other.max) },
        }
    }
}

#[derive(Clone)]
struct RangeState {
    locals: [IntRange; 256],
    globals: BTreeMap<u32, IntRange>,
}

impl RangeState {
    fn unknown() -> Self {
        Self { locals: [IntRange::UNKNOWN; 256], globals: BTreeMap::new() }
    }

    fn global(&self, index: u32) -> IntRange {
        self.globals.get(&index).copied().unwrap_or(IntRange::UNKNOWN)
    }

    fn set_global(&mut self, index: u32, range: IntRange) {
        if range == IntRange::UNKNOWN {
            self.globals.remove(&index);
        } else {
            self.globals.insert(index, range);
        }
    }

    fn join(&mut self, other: &Self, widen: bool) -> bool {
        let mut changed = false;
        for (current, incoming) in self.locals.iter_mut().zip(other.locals.iter()) {
            let next = current.join(*incoming, widen);
            changed |= next != *current;
            *current = next;
        }
        self.globals.retain(|index, current| {
            let next = current.join(other.global(*index), widen);
            changed |= next != *current;
            *current = next;
            next != IntRange::UNKNOWN
        });
        changed
    }

    fn increment(&mut self, register: u8, amount: i64) {
        self.locals[register as usize] = self.locals[register as usize]
            .binary(IntRange::constant(amount), |left, right| left + right);
    }

    fn transfer(&mut self, op: OpCode, constants: &[Value], types: &[TypeTag; 256]) {
        match op {
            OpCode::LoadConst { dst, idx } => {
                self.locals[dst as usize] = constants.get(idx as usize)
                    .filter(|value| value.is_int())
                    .map(|value| IntRange::constant(value.as_i64()))
                    .unwrap_or(IntRange::UNKNOWN);
            }
            OpCode::Move { dst, src } => self.locals[dst as usize] = self.locals[src as usize],
            OpCode::GetVar { dst, idx } => self.locals[dst as usize] = self.global(idx),
            OpCode::SetVar { idx, src } => self.set_global(idx, self.locals[src as usize]),
            OpCode::Add { dst, src1, src2 }
            | OpCode::Sub { dst, src1, src2 }
            | OpCode::Mul { dst, src1, src2 }
            | OpCode::Mod { dst, src1, src2 } => {
                let left = self.locals[src1 as usize];
                let right = self.locals[src2 as usize];
                let range = if types[src1 as usize] != TypeTag::Int
                    || types[src2 as usize] != TypeTag::Int
                {
                    IntRange::UNKNOWN
                } else {
                    match op {
                        OpCode::Add { .. } => left.binary(right, |a, b| a + b),
                        OpCode::Sub { .. } => left.binary(right, |a, b| a - b),
                        OpCode::Mul { .. } => left.binary(right, |a, b| a * b),
                        OpCode::Mod { .. } if right.min == right.max && right.min > 0 => {
                            let bound = right.min - 1;
                            IntRange {
                                min: if left.min >= 0 { 0 } else { -bound },
                                max: if left.max <= 0 { 0 } else { bound },
                            }
                        }
                        _ => IntRange::UNKNOWN,
                    }
                };
                self.locals[dst as usize] = range;
            }
            OpCode::IncLocal { reg } | OpCode::LoopNext { reg, .. } => self.increment(reg, 1),
            OpCode::DecLocal { reg } | OpCode::LoopPrev { reg, .. } => self.increment(reg, -1),
            OpCode::IncLocalLoopNext { inc_reg, reg, .. } => {
                self.increment(reg, 1);
                self.increment(inc_reg, 1);
            }
            OpCode::DecLocalLoopPrev { dec_reg, reg, .. } => {
                self.increment(reg, -1);
                self.increment(dec_reg, -1);
            }
            OpCode::IncVar { idx } | OpCode::DecVar { idx } => {
                let amount = if matches!(op, OpCode::IncVar { .. }) { 1 } else { -1 };
                let next = self.global(idx).binary(IntRange::constant(amount), |a, b| a + b);
                self.set_global(idx, next);
            }
            OpCode::IncVarLoopNext { g_idx, reg, .. }
            | OpCode::DecVarLoopPrev { g_idx, reg, .. } => {
                let amount = if matches!(op, OpCode::IncVarLoopNext { .. }) { 1 } else { -1 };
                let next = self.global(g_idx).binary(IntRange::constant(amount), |a, b| a + b);
                self.set_global(g_idx, next);
                self.increment(reg, amount);
            }
            OpCode::Equal { dst, .. } | OpCode::NotEqual { dst, .. }
            | OpCode::Less { dst, .. } | OpCode::LessEqual { dst, .. }
            | OpCode::Greater { dst, .. } | OpCode::GreaterEqual { dst, .. }
            | OpCode::PerfMs { dst } | OpCode::PerfUs { dst } | OpCode::PerfNs { dst } => {
                self.locals[dst as usize] = IntRange::UNKNOWN;
            }
            OpCode::Jump { .. } | OpCode::JumpIfTrue { .. } | OpCode::JumpIfFalse { .. }
            | OpCode::Return { .. } | OpCode::ReturnVoid | OpCode::Halt => {}
            _ => *self = Self::unknown(),
        }
    }
}

pub fn analyze_nonnegative_remainders(
    bytecode: &[OpCode],
    constants: &[Value],
    types: &[[TypeTag; 256]],
) -> Vec<bool> {
    let mut nonnegative = vec![false; bytecode.len()];
    if !bytecode.iter().any(|op| matches!(op, OpCode::Mod { .. })) {
        return nonnegative;
    }
    let mut states: Vec<Option<RangeState>> = vec![None; bytecode.len()];
    states[0] = Some(RangeState::unknown());
    let mut revisions = vec![0_u8; bytecode.len()];
    let mut queued = vec![false; bytecode.len()];
    let mut work = VecDeque::from([0]);
    queued[0] = true;

    while let Some(ip) = work.pop_front() {
        queued[ip] = false;
        let mut next = states[ip].as_ref().unwrap().clone();
        let op = bytecode[ip];
        next.transfer(op, constants, &types[ip]);
        let mut successors = [None, None];
        if let Some(target) = op.jump_target() {
            successors[0] = Some(target as usize);
            if !op.is_unconditional_jump() {
                successors[1] = Some(ip + 1);
            }
        } else if !op.is_return() && !op.is_halt() {
            successors[0] = Some(ip + 1);
        }
        for successor in successors.into_iter().flatten().filter(|&index| index < bytecode.len()) {
            let changed = if let Some(current) = &mut states[successor] {
                current.join(&next, successor <= ip && revisions[successor] >= 3)
            } else {
                states[successor] = Some(next.clone());
                true
            };
            if changed {
                revisions[successor] = revisions[successor].saturating_add(1);
                if !queued[successor] {
                    queued[successor] = true;
                    work.push_back(successor);
                }
            }
        }
    }

    for (ip, op) in bytecode.iter().enumerate() {
        if let OpCode::Mod { src1, .. } = op {
            nonnegative[ip] = states[ip].as_ref()
                .is_some_and(|state| state.locals[*src1 as usize].min >= 0);
        }
    }
    nonnegative
}
