use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, AtomicUsize, AtomicBool};
use super::opcode::OpCode;
use crate::vm::value::Value;
use super::opcode::TypeTag;

pub const HALT_LEVEL_ERROR: u8 = 0;
pub const HALT_LEVEL_FATAL: u8 = 1;
static NEXT_CHUNK_ID: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone)]
pub struct Chunk {
    pub bytecode: Arc<Vec<OpCode>>,
    pub spans: Arc<Vec<crate::error::Span>>,
    pub is_fiber: bool,
    pub max_locals: usize,
    pub call_count: Arc<AtomicUsize>,
    pub jit_ptr: Arc<AtomicPtr<std::ffi::c_void>>,
    pub name: String,
    pub arity: usize,
    pub uses_heap: Arc<AtomicBool>,
    pub used_locals: Arc<Vec<u8>>,
    pub ret_default: Option<Value>,
    pub param_types: Vec<TypeTag>,
    pub halt_pads: Arc<Vec<(u8, usize)>>,
    pub(crate) sql_predicate: Option<Arc<crate::vm::object::sql_filter::SqlPredicate>>,
    pub(crate) program_values: Option<Arc<crate::compiler::constant_pool::ProgramValues>>,
    pub(crate) id: usize,
}

impl Chunk {
    pub fn new(bytecode: Vec<OpCode>, spans: Vec<crate::error::Span>, is_fiber: bool, max_locals: usize, name: String, arity: usize) -> Self {
        let used_locals = crate::jit::analysis::analyze_chunk_locals(&bytecode);
        Self {
            bytecode: Arc::new(bytecode),
            spans: Arc::new(spans),
            is_fiber,
            max_locals,
            call_count: Arc::new(AtomicUsize::new(0)),
            jit_ptr: Arc::new(AtomicPtr::new(std::ptr::null_mut())),
            name,
            arity,
            uses_heap: Arc::new(AtomicBool::new(true)),
            used_locals: Arc::new(used_locals),
            ret_default: None,
            param_types: Vec::new(),
            halt_pads: Arc::new(Vec::new()),
            sql_predicate: None,
            program_values: None,
            id: NEXT_CHUNK_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}
