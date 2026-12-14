use std::ops::Range;

pub(crate) const REGISTER_LIMIT: usize = u8::MAX as usize + 1;

#[derive(Clone, Copy)]
pub(crate) struct MethodCallWindow {
    base: usize,
    end: usize,
}

impl MethodCallWindow {
    pub(crate) fn new(base: u8, arg_count: usize) -> Option<Self> {
        let base = usize::from(base);
        let end = (base + 1).checked_add(arg_count)?;
        (end <= REGISTER_LIMIT).then_some(Self { base, end })
    }

    pub(crate) fn arguments(self) -> Range<usize> {
        self.base + 1..self.end
    }

    pub(crate) fn registers(self) -> Range<usize> {
        self.base..self.end
    }

    pub(crate) fn fits(self, dst: u8, local_count: usize) -> bool {
        usize::from(dst) < local_count && self.end <= local_count
    }

    pub(crate) fn next_argument(base: u8, arg_count: u8) -> Option<u8> {
        let window = Self::new(base, usize::from(arg_count) + 1)?;
        Some((window.end - 1) as u8)
    }
}
