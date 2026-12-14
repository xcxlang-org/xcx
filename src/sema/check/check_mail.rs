use crate::error::Span;
use crate::frontend::ast::{Argument, Type};
use crate::mail::contract::TemplateOperation;
use crate::sema::error::error_kind::TypeErrorKind;
use crate::sema::error::type_error::TypeError;
use crate::sema::symbol::symbol_table::SymbolTable;
use super::checker::Checker;

impl<'a> Checker<'a> {
    pub(crate) fn check_mail_template(&mut self, method: &str, args: &[Argument], symbols: &mut SymbolTable<'_>, errors: &mut Vec<TypeError>, span: &Span) -> Type {
        let Some(operation) = TemplateOperation::from_name(method) else {
            errors.push(TypeError { kind: TypeErrorKind::Other(format!("[S110] Unknown mail operation: {method}")), span: span.clone() });
            for argument in args { self.check_expr(argument.expr(), symbols, errors); }
            return Type::Unknown;
        };
        let expected_count = if operation == TemplateOperation::Escape { 1 } else { 2 };
        if args.len() != expected_count {
            errors.push(TypeError { kind: TypeErrorKind::InvalidArgumentCount { expected: expected_count, actual: args.len() }, span: span.clone() });
        }
        for (index, argument) in args.iter().enumerate() {
            if matches!(argument, Argument::Named(_, _)) {
                errors.push(TypeError { kind: TypeErrorKind::Other("Mail template operations require positional arguments".into()), span: argument.expr().span.clone() });
            }
            let actual = self.check_expr(argument.expr(), symbols, errors);
            let expected = if index == 0 { Type::String } else { Type::Json };
            if index < expected_count && actual != expected && actual != Type::Unknown {
                errors.push(TypeError { kind: TypeErrorKind::TypeMismatch { expected, actual }, span: argument.expr().span.clone() });
            }
        }
        Type::String
    }
}
