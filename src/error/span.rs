#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Span {
    /// File registry index (0 = the main file).
    pub file: usize,
    pub line: usize,
    pub col: usize,
    pub len: usize,
}
