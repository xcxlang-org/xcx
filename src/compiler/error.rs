use crate::error::Span;
use super::registers::REGISTER_LIMIT;

#[derive(Debug, Clone, PartialEq)]
pub struct CompileError {
    pub span: Option<Span>,
    kind: CompileErrorKind,
}

#[derive(Debug, Clone, PartialEq)]
enum CompileErrorKind {
    RegisterCapacity,
    UndefinedVariable(String),
}

impl CompileError {
    pub(crate) fn register_capacity() -> Self {
        Self { span: None, kind: CompileErrorKind::RegisterCapacity }
    }

    pub(crate) fn is_register_capacity(&self) -> bool {
        self.kind == CompileErrorKind::RegisterCapacity
    }

    pub(crate) fn undefined_variable(name: String) -> Self {
        Self { span: None, kind: CompileErrorKind::UndefinedVariable(name) }
    }

    pub(crate) fn at(mut self, span: Span) -> Self {
        self.span.get_or_insert(span);
        self
    }
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.kind {
            CompileErrorKind::RegisterCapacity => write!(formatter, "[S119] Function exceeds the limit of {REGISTER_LIMIT} registers; reduce simultaneous locals or expression complexity"),
            CompileErrorKind::UndefinedVariable(name) => write!(formatter, "[S101] Undefined variable: {name}"),
        }
    }
}

impl std::error::Error for CompileError {}

pub type CompileResult<T> = Result<T, CompileError>;
