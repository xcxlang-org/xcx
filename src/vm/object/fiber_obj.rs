use crate::vm::value::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiberStatus {
    Suspended,
    Running,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub struct FiberObj {
    pub func_id: usize,
    pub ip: usize,
    pub locals: Vec<Value>,
    pub status: FiberStatus,
    pub is_done: bool,
    pub yielded_value: Option<Value>,
    pub trace_revision: u64,
    pub saved_halt: Option<(u8, String, bool)>,
}

impl Drop for FiberObj {
    fn drop(&mut self) {
        for val in self.locals.iter() {
            unsafe { val.dec_ref(); }
        }
        if let Some(value) = self.yielded_value {
            unsafe { value.dec_ref(); }
        }
    }
}

impl PartialEq for FiberObj {
    fn eq(&self, other: &Self) -> bool { std::ptr::eq(self, other) }
}
impl Eq for FiberObj {}
