use crate::frontend::ast::{Argument, Type};
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::error::type_error::TypeError;
use crate::sema::error::error_kind::TypeErrorKind;
use crate::intern::StringId;
use crate::error::span::Span;
use super::checker::Checker;

impl<'a> Checker<'a> {
    pub(crate) fn check_function_call(
        &mut self,
        name: &StringId,
        args: &[Argument],
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) -> Type {
        let name_str = self.interner.lookup(*name).trim().to_string();
        let actual_types = self.check_argument_list(args, symbols, errors, false);
        if let Some(sig) = self.functions.get(&name_str) {
            let ret = sig.return_type.clone().unwrap_or(Type::Unknown);
            if args.len() != sig.params.len() {
                errors.push(TypeError {
                    kind: TypeErrorKind::InvalidArgumentCount { expected: sig.params.len(), actual: args.len() },
                    span: span.clone(),
                });
            }

            for ((arg, actual), expected) in args.iter().zip(actual_types).zip(&sig.params) {
                let incompatible = if name_str == "i" {
                    self.is_compatible(&Type::Bool, &actual)
                } else {
                    actual != Type::Unknown && !self.is_compatible(expected, &actual)
                };
                if incompatible {
                    errors.push(TypeError {
                        kind: TypeErrorKind::TypeMismatch {
                            expected: if name_str == "i" { Type::Int } else { expected.clone() },
                            actual,
                        },
                        span: arg.expr().span,
                    });
                }
            }
            if sig.is_fiber {
                Type::Fiber(Some(Box::new(ret)))
            } else {
                ret
            }
        } else {
            match symbols.lookup(&name_str) {
                Some(Type::Fiber(inner)) => Type::Fiber(Some(inner.unwrap_or_else(|| Box::new(Type::Unknown)))),
                Some(_) => Type::Unknown,
                None => {
                    errors.push(TypeError { kind: TypeErrorKind::UndefinedVariable(name_str), span: *span });
                    Type::Unknown
                }
            }
        }
    }
}
