use crate::vm::opcode::{OpCode, TypeTag};
use crate::vm::value::Value;

pub fn analyze_scalar_locals(
    bytecode: &[OpCode],
    constants: &[Value],
    arity: usize,
    types: &[[TypeTag; 256]],
) -> [bool; 256] {
    let mut scalar = [true; 256];
    scalar[..arity.min(256)].fill(false);

    loop {
        let before = scalar;
        for (ip, op) in bytecode.iter().enumerate() {
            let writes = scalar_writes(*op, constants, types.get(ip), |reg| scalar[reg as usize]);
            for (register, result) in writes {
                if let Some(register) = register {
                    scalar[register as usize] &= result;
                }
            }
        }
        if scalar == before {
            return scalar;
        }
    }
}

pub(super) fn scalar_writes(
    op: OpCode,
    constants: &[Value],
    types: Option<&[TypeTag; 256]>,
    is_scalar: impl Fn(u8) -> bool,
) -> [(Option<u8>, bool); 3] {
    match op {
        OpCode::IncLocalLoopNext { inc_reg, reg, .. } => {
            [(Some(inc_reg), true), (Some(reg), true), (None, false)]
        }
        OpCode::DecLocalLoopPrev { dec_reg, reg, .. } => {
            [(Some(dec_reg), true), (Some(reg), true), (None, false)]
        }
        OpCode::TableIter { idx_reg, row_reg, limit_reg, .. } => {
            [(Some(idx_reg), true), (Some(row_reg), false), (Some(limit_reg), true)]
        }
        OpCode::StrAppendLocal { local_idx, .. } => {
            [(Some(local_idx), false), (None, false), (None, false)]
        }
        OpCode::DecLocal { reg }
        | OpCode::LoopPrev { reg, .. }
        | OpCode::DecVarLoopPrev { reg, .. } => {
            [(Some(reg), true), (None, false), (None, false)]
        }
        _ => {
            let result = match op {
                OpCode::LoadConst { idx, .. } => constants.get(idx as usize)
                    .is_some_and(|value| value.is_int() || value.is_float() || value.is_bool()),
                OpCode::Move { src, .. } => is_scalar(src),
                OpCode::Add { src1, src2, .. }
                | OpCode::Sub { src1, src2, .. }
                | OpCode::Mul { src1, src2, .. }
                | OpCode::Div { src1, src2, .. }
                | OpCode::Mod { src1, src2, .. }
                | OpCode::Pow { src1, src2, .. } => types.is_some_and(|row| {
                    matches!(row[src1 as usize], TypeTag::Int | TypeTag::Float)
                        && matches!(row[src2 as usize], TypeTag::Int | TypeTag::Float)
                }),
                OpCode::Neg { src, .. } => types.is_some_and(|row| {
                    matches!(row[src as usize], TypeTag::Int | TypeTag::Float)
                }),
                OpCode::Equal { .. } | OpCode::NotEqual { .. }
                | OpCode::Less { .. } | OpCode::LessEqual { .. }
                | OpCode::Greater { .. } | OpCode::GreaterEqual { .. }
                | OpCode::And { .. } | OpCode::Or { .. } | OpCode::Not { .. }
                | OpCode::Has { .. } | OpCode::IntConcat { .. }
                | OpCode::CastInt { .. } | OpCode::CastFloat { .. } | OpCode::CastBool { .. }
                | OpCode::IncLocal { .. } | OpCode::LoopNext { .. }
                | OpCode::IncVarLoopNext { .. } | OpCode::ArrayLoopNext { .. }
                | OpCode::PerfMs { .. } | OpCode::PerfUs { .. } | OpCode::PerfNs { .. }
                | OpCode::RandomInt { .. } | OpCode::RandomFloat { .. } => true,
                _ => false,
            };
            [(op.dst_reg(), result), (None, false), (None, false)]
        }
    }
}
