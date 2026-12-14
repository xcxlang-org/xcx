pub mod abi;
mod argument_tags;
pub mod builder;
pub mod jit;
pub mod nan_ops;
pub mod emit_arith;
pub mod emit_control;
pub mod emit_load_store;
pub mod emit_call;
pub mod emit_method_call;
pub mod emit_object;
pub mod symbols;
pub mod codegen_ctx;
pub mod type_inference;
pub mod analysis;
pub mod emit_halt;

pub mod compiler_method;
pub use abi::{JITFunction, MethodJitFunction};
pub use jit::JIT;

pub(crate) const FUNCTION_ALIGN_BYTES: u32 = 64;
