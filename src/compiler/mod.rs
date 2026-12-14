pub mod compiler;
pub mod compile_stmt;
pub mod compile_control;
pub mod compile_match;
pub mod compile_fiber;
pub mod compile_table;
pub mod compile_query;
pub mod captures;
pub mod compile_expr;
pub mod compile_decl;
pub mod compile_fn;
pub mod emit;
pub mod scope_tracker;
pub mod constant_pool;
pub mod mapping;
pub mod defaults;
pub mod globals;
pub mod error;
pub mod registers;
pub(crate) mod mail;

pub use compiler::{CompiledProgram, Compiler, CompileContext, FunctionCompiler};
pub use error::{CompileError, CompileResult};

