use super::error::{CompileError, CompileResult};

pub const REGISTER_LIMIT: usize = crate::vm::opcode::method_window::REGISTER_LIMIT;

pub(crate) fn method_argument_register(base: u8, arg_count: u8) -> CompileResult<u8> {
    crate::vm::opcode::MethodCallWindow::next_argument(base, arg_count)
        .ok_or_else(CompileError::register_capacity)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterWindow {
    start: u8,
    end: usize,
}

impl RegisterWindow {
    pub fn new(start: usize, count: usize) -> CompileResult<Self> {
        let end = start.checked_add(count).ok_or_else(CompileError::register_capacity)?;
        if count == 0 || end > REGISTER_LIMIT {
            return Err(CompileError::register_capacity());
        }
        Ok(Self { start: start as u8, end })
    }

    pub fn base(self) -> u8 { self.start }

    pub fn end(self) -> usize { self.end }

    pub fn register(self, offset: usize) -> CompileResult<u8> {
        let slot = usize::from(self.start).checked_add(offset).ok_or_else(CompileError::register_capacity)?;
        if slot >= self.end { return Err(CompileError::register_capacity()); }
        Ok(slot as u8)
    }
}

pub fn register_at(slot: usize) -> CompileResult<u8> {
    u8::try_from(slot).map_err(|_| CompileError::register_capacity())
}
