use cranelift::prelude::*;
use codegen::ir::MemFlags;
use crate::vm::value::Value as VMValue;

/// JIT ABI: (out_ptr, locals_ptr, globals_ptr, consts_ptr, vm_ptr, exec_ptr, shutdown_ptr).
pub type JITFunction = unsafe extern "C" fn(
    *mut VMValue,        // out_ptr
    *mut VMValue,        // locals_ptr
    *mut VMValue,        // globals_ptr
    *const VMValue,      // consts_ptr
    *mut crate::vm::core::vm::VM,
    *mut crate::vm::core::executor::Executor,
    *const bool,
) -> i32;
pub type MethodJitFunction = JITFunction;

#[inline(always)]
pub fn trusted() -> MemFlags {
    let mut f = MemFlags::new();
    f.set_notrap();
    f.set_aligned();
    f
}

#[inline]
pub fn decode_floatcc(cc: u8) -> FloatCC {
    match cc {
        0 => FloatCC::Equal,
        1 => FloatCC::NotEqual,
        2 => FloatCC::GreaterThan,
        3 => FloatCC::LessThan,
        4 => FloatCC::GreaterThanOrEqual,
        5 => FloatCC::LessThanOrEqual,
        _ => FloatCC::Equal,
    }
}
