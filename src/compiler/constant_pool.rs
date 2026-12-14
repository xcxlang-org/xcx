use crate::vm::value::Value;
use crate::compiler::compiler::CompileContext;
use crate::vm::opcode::Chunk;
use std::sync::Arc;

pub(crate) struct ProgramValues {
    pub(crate) constants: Arc<Vec<Value>>,
    pub(crate) defaults: Vec<Value>,
}

impl Drop for ProgramValues {
    fn drop(&mut self) {
        for value in self.constants.iter().chain(&self.defaults) {
            unsafe { value.dec_ref(); }
        }
    }
}

pub(super) fn discard_values(
    constants: &mut Vec<Value>,
    functions: &mut Vec<Arc<Chunk>>,
    first_constant: usize,
    first_function: usize,
) {
    for value in constants.drain(first_constant..) {
        unsafe { value.dec_ref(); }
    }
    for function in functions.drain(first_function..) {
        if let Some(value) = function.ret_default {
            unsafe { value.dec_ref(); }
        }
    }
}

pub(crate) fn add_string_constant(
    constants: &mut Vec<Value>,
    indices: &mut std::collections::HashMap<Vec<u8>, usize>,
    val: Value,
) -> u32 {
    let s = val.as_string();
    if let Some(&idx) = indices.get(&s.data) {
        unsafe { val.dec_ref(); }
        return idx as u32;
    }
    let idx = constants.len();
    indices.insert(s.data.clone(), idx);
    constants.push(val);
    idx as u32
}

impl<'a> CompileContext<'a> {
    pub fn add_constant(&mut self, val: Value) -> u32 {
        if val.is_string() {
            add_string_constant(self.constants, self.string_constants, val)
        } else if val.is_int() || val.is_float() {
            let key = (val.bits, val.tag);
            if let Some(&idx) = self.numeric_constants.get(&key) {
                idx as u32
            } else {
                let idx = self.constants.len();
                self.numeric_constants.insert(key, idx);
                self.constants.push(val);
                idx as u32
            }
        } else {
            self.constants.push(val);
            (self.constants.len() - 1) as u32
        }
    }
}
