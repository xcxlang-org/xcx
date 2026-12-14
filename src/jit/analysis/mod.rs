mod calls;
mod globals;
mod hints;
mod locals;
mod loop_headers;
mod pointers;
mod ranges;
mod scalars;
mod scalar_lifetimes;

pub use calls::chunk_touches_executor_stack;
pub use globals::{analyze_chunk_globals, analyze_global_int_regs, analyze_global_slot_accesses, analyze_global_slot_writes};
pub use hints::{analyze_bool_array_regs, getvar_inc_elidable};
pub use locals::{analyze_chunk_locals, analyze_chunk_locals_init, analyze_chunk_read_locals};
pub use loop_headers::native_loop_headers;
pub use pointers::{analyze_heap_capable_regs, analyze_maybe_ptr_regs};
pub use ranges::analyze_nonnegative_remainders;
pub use scalars::analyze_scalar_locals;
pub use scalar_lifetimes::analyze_scalar_lifetimes;
