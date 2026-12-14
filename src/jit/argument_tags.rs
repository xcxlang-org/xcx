use cranelift::prelude::*;
use cranelift_codegen::ir::{InstructionData, Opcode};
use crate::vm::opcode::Chunk;

fn constant_tag(builder: &FunctionBuilder<'_>, value: Value) -> Option<u64> {
    let instruction = builder.func.dfg.value_def(value).inst()?;
    match builder.func.dfg.insts[instruction] {
        InstructionData::UnaryImm { opcode: Opcode::Iconst, imm } => Some(imm.bits() as u64),
        _ => None,
    }
}

pub(crate) fn proven(
    builder: &FunctionBuilder<'_>,
    chunk: &Chunk,
    tags: impl IntoIterator<Item = Value>,
) -> bool {
    chunk.param_types.iter().take(chunk.arity).zip(tags).all(|(&ty, tag)| {
        crate::jit::type_inference::runtime_value_tag(ty)
            .is_none_or(|expected| constant_tag(builder, tag) == Some(expected))
    })
}

pub(crate) fn guard(
    builder: &mut FunctionBuilder<'_>,
    chunk: &Chunk,
    tags: impl IntoIterator<Item = Value>,
) -> Option<Value> {
    let mut fits = None;
    for (&ty, tag) in chunk.param_types.iter().take(chunk.arity).zip(tags) {
        let Some(expected) = crate::jit::type_inference::runtime_value_tag(ty) else { continue };
        if constant_tag(builder, tag) == Some(expected) { continue; }
        let matches = builder.ins().icmp_imm(IntCC::Equal, tag, expected as i64);
        fits = Some(fits.map_or(matches, |prior| builder.ins().band(prior, matches)));
    }
    fits
}
