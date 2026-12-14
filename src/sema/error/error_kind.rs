use crate::frontend::ast::Type;
use crate::frontend::lexer::TokenKind;

pub(crate) const D401_MESSAGE: &str = "Rule D401: remove() requires .where() filter";

#[derive(Debug, PartialEq)]
pub enum TypeErrorKind {
    UndefinedVariable(String),
    RedefinedVariable(String),
    ConstReassignment(String),
    TypeMismatch { expected: Type, actual: Type },
    InvalidBinaryOp { op: TokenKind, left: Type, right: Type },
    BreakOutsideLoop,
    ContinueOutsideLoop,
    YieldOutsideFiber,
    FiberTypeMismatch,
    MissingTypedFiberYieldValue,
    ReturnTypeMismatchInFiber,
    FiberMayEndWithoutReturn,
    WherePredicateNameCollision { var_name: String, column_name: String },
    SqliteStringPredicateMethod(String),
    IndexAccessNotSupported(Type),
    PropertyNotFound { base_type: Type, property: String },
    MethodNotFound { base_type: Type, method: String },
    TableRowCountMismatch { expected: usize, actual: usize },
    InvalidArgumentCount { expected: usize, actual: usize },
    MatchIndefiniteValue,
    ReservedCastName(String),
    NestedDefinition(String),
    CannotIterateOverVoidFiber,
    CannotRunTypedFiber,
    InvalidDateLiteral(String),
    HaltCodeOutOfRange(i64),
    HaltCodeOnNonFatal,
    Other(String),
}

impl TypeErrorKind {
    pub fn to_diagnostic_message(&self) -> String {
        match self {
            TypeErrorKind::UndefinedVariable(name) =>
                format!("[S101] Undefined variable: {}", name),
            TypeErrorKind::RedefinedVariable(name) =>
                format!("[S102] Redefined variable: {}", name),
            TypeErrorKind::TypeMismatch { expected, actual } =>
                format!("[S103] Type mismatch: expected {}, got {}", expected, actual),
            TypeErrorKind::InvalidBinaryOp { op, left, right } =>
                format!("[S104] Invalid operation {:?} between {} and {}", op, left, right),
            TypeErrorKind::ConstReassignment(name) =>
                format!("[S105] Cannot reassign to constant variable: {}", name),
            TypeErrorKind::BreakOutsideLoop =>
                "[S106] Break statement outside of loop".to_string(),
            TypeErrorKind::ContinueOutsideLoop =>
                "[S107] Continue statement outside of loop".to_string(),
            TypeErrorKind::IndexAccessNotSupported(ty) =>
                format!("[S108] Index access not supported for type {}", ty),
            TypeErrorKind::PropertyNotFound { base_type, property } =>
                format!("[S109] Property '{}' not found on type {}", property, base_type),
            TypeErrorKind::MethodNotFound { base_type, method } =>
                format!("[S110] Method '{}' not found on type {}", method, base_type),
            TypeErrorKind::InvalidArgumentCount { expected, actual } =>
                format!("[S111] Incorrect number of arguments: expected {}, got {}", expected, actual),
            TypeErrorKind::MatchIndefiniteValue =>
                "[S113] A variable initialized from 'match' must produce a definite value — add an 'else' arm or an unguarded alias arm".to_string(),
            TypeErrorKind::ReservedCastName(name) =>
                format!("[S114] '{}' is reserved by the documented i()/f()/s()/b() type casts — choose a different name", name),
            TypeErrorKind::NestedDefinition(name) =>
                format!("[S115] Function or fiber '{}' is defined inside another function or fiber body — declare definitions at the top level of a file", name),
            TypeErrorKind::YieldOutsideFiber =>
                "[S208] 'yield' used outside a fiber body".to_string(),
            TypeErrorKind::FiberTypeMismatch =>
                "[S209] Cannot use 'yield expr;' inside a void fiber — use 'yield;' instead".to_string(),
            TypeErrorKind::MissingTypedFiberYieldValue =>
                "[S209] Typed fiber requires a value in 'yield expr;'".to_string(),
            TypeErrorKind::ReturnTypeMismatchInFiber =>
                "[S210] Typed fiber requires 'return expr;' not plain 'return;'".to_string(),
            TypeErrorKind::FiberMayEndWithoutReturn =>
                "[S210] A path through this typed fiber can reach the end of its body without returning a value".to_string(),
            TypeErrorKind::CannotIterateOverVoidFiber =>
                "[S211] Cannot iterate over a void fiber (fiber without yield)".to_string(),
            TypeErrorKind::CannotRunTypedFiber =>
                "[S212] Cannot call .run() on a typed fiber (use for loop instead)".to_string(),
            TypeErrorKind::InvalidDateLiteral(name) =>
                format!("[S116] Invalid date literal '{}': does not match 'YYYY-MM-DD' or the given format", name),
            TypeErrorKind::HaltCodeOutOfRange(code) =>
                format!("[S117] halt code literal {} is out of range: a literal must be between 1 and 255", code),
            TypeErrorKind::HaltCodeOnNonFatal =>
                "[S118] The @code modifier exists only on 'halt.fatal'".to_string(),
            TypeErrorKind::WherePredicateNameCollision { var_name, column_name } =>
                format!("[S301] Variable name '{}' conflicts with column '{}' in .where() predicate — rename the local variable",
                    var_name, column_name),
            TypeErrorKind::SqliteStringPredicateMethod(method) =>
                format!("String method '.{method}()' is not supported in SQLite .where() predicates"),
            TypeErrorKind::TableRowCountMismatch { expected, actual } =>
                format!("[S302] Table row has {} columns, but schema expects {}", actual, expected),
            TypeErrorKind::Other(msg) => msg.clone(),
        }
    }
}
