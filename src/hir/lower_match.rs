use crate::frontend::ast::{Stmt, Expr, MatchArm, MatchPattern, MatchValue};
use crate::intern::StringId;
use crate::sema::types::Type;
use std::collections::HashMap;
use super::hir::{HirStmt, HirStmtKind, HirExpr, HirExprKind, HirBinOp, HirLocal, HirBranch};
use super::lower_stmt::{lower_stmt, HirFuncBuilder};
use super::lower_expr::lower_expr;

#[allow(clippy::too_many_arguments)]
pub fn lower_match(
    value: &Expr,
    arms: &[MatchArm],
    else_arm: &Option<Vec<Stmt>>,
    target: &Option<(bool, Box<Type>, StringId)>,
    value_ty: &Type,
    span: &crate::error::Span,
    builder: &mut HirFuncBuilder,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
) -> Vec<HirStmt> {
    let temp = builder.define_local(StringId(u32::MAX), value_ty.clone(), false);
    let mut out = vec![HirStmt {
        kind: HirStmtKind::VarDecl {
            local: temp,
            value: Some(Box::new(lower_expr(value, &snapshot(builder), func_indices, globals))),
        },
        span: span.clone(),
    }];


    let target_local = target.as_ref().map(|(is_const, ty, name)| {
        let local = builder.define_local(*name, (**ty).clone(), *is_const);
        out.push(HirStmt {
            kind: HirStmtKind::VarDecl { local, value: None },
            span: span.clone(),
        });
        local
    });


    let mut alias_defined: Vec<StringId> = Vec::new();
    for arm in arms {
        if let MatchPattern::Alias(name) = &arm.pattern {
            if !alias_defined.contains(name) {
                let local = builder.define_local(*name, value_ty.clone(), false);
                out.push(HirStmt {
                    kind: HirStmtKind::VarDecl {
                        local,
                        value: Some(Box::new(hir_local(temp, value_ty, &arm.span))),
                    },
                    span: arm.span.clone(),
                });
                alias_defined.push(*name);
            }
        }
    }

    let group = builder.define_branch_group(arms.len() + usize::from(else_arm.is_some()));
    let mut lowered_arms: Vec<(Box<HirExpr>, Vec<HirStmt>)> = Vec::new();
    for (index, arm) in arms.iter().enumerate() {
        let parent = builder.enter_branch(HirBranch { group, arm: index });
        let mut body = Vec::new();
        let pattern_cond = match &arm.pattern {
            MatchPattern::Values(values) => {
                let mut conds = values.iter().map(|v| {
                    match_value_cond(v, temp, value_ty, &arm.span, builder, func_indices, globals)
                });
                let first = conds.next().unwrap_or_else(|| hir_bool(true, &arm.span));
                Some(conds.fold(first, |acc, c| hir_binary(acc, HirBinOp::Or, c, &arm.span)))
            }
            MatchPattern::Alias(_) => None,
        };

        let mut cond = pattern_cond;
        if let Some(guard) = &arm.guard {
            let guard_hir = lower_expr(guard, &snapshot(builder), func_indices, globals);
            cond = Some(match cond {
                Some(c) => hir_binary(c, HirBinOp::And, guard_hir, &guard.span),
                None => guard_hir,
            });
        }

        match (target_local, arm.body.first()) {
            (Some(local), Some(Stmt { kind: crate::frontend::ast::StmtKind::ExprStmt(expr), .. })) => {
                body.push(HirStmt {
                    kind: HirStmtKind::Assign {
                        local,
                        value: Box::new(lower_expr(expr, &snapshot(builder), func_indices, globals)),
                    },
                    span: arm.span.clone(),
                });
            }
            _ => {
                for s in &arm.body {
                    body.extend(lower_stmt(s, builder, func_indices, globals));
                }
            }
        }
        builder.exit_branch(parent);

        lowered_arms.push((Box::new(cond.unwrap_or_else(|| hir_bool(true, &arm.span))), body));
    }

    let else_branch = else_arm.as_ref().map(|branch| {
        let parent = builder.enter_branch(HirBranch { group, arm: arms.len() });
        let mut body = Vec::new();
        match (target_local, branch.first()) {
            (Some(local), Some(Stmt { kind: crate::frontend::ast::StmtKind::ExprStmt(expr), .. })) => {
                body.push(HirStmt {
                    kind: HirStmtKind::Assign {
                        local,
                        value: Box::new(lower_expr(expr, &snapshot(builder), func_indices, globals)),
                    },
                    span: span.clone(),
                });
            }
            _ => {
                for s in branch {
                    body.extend(lower_stmt(s, builder, func_indices, globals));
                }
            }
        }
        builder.exit_branch(parent);
        body
    });

    let mut arms_iter = lowered_arms.into_iter();
    let (first_cond, first_body) = arms_iter.next().expect("parser guarantees at least one arm");
    out.push(HirStmt {
        kind: HirStmtKind::If {
            group,
            condition: first_cond,
            then_branch: first_body,
            else_ifs: arms_iter.collect(),
            else_branch,
        },
        span: span.clone(),
    });
    out
}

fn match_value_cond(
    value: &MatchValue,
    temp: HirLocal,
    value_ty: &Type,
    span: &crate::error::Span,
    builder: &HirFuncBuilder,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
) -> HirExpr {
    let locals = snapshot(builder);
    match value {
        MatchValue::Literal(lit) => hir_binary(
            hir_local(temp, value_ty, span),
            HirBinOp::Equal,
            lower_expr(lit, &locals, func_indices, globals),
            span,
        ),
        MatchValue::Range { start, end } => {
            let start_hir = lower_expr(start, &locals, func_indices, globals);
            let end_hir = lower_expr(end, &locals, func_indices, globals);
            let ge = hir_binary(hir_local(temp, value_ty, span), HirBinOp::GreaterEqual, start_hir, span);
            let le = hir_binary(hir_local(temp, value_ty, span), HirBinOp::LessEqual, end_hir, span);
            hir_binary(ge, HirBinOp::And, le, span)
        }
    }
}

fn hir_local(local: HirLocal, ty: &Type, span: &crate::error::Span) -> HirExpr {
    HirExpr { kind: HirExprKind::Local(local), span: span.clone(), ty: ty.clone() }
}

fn hir_bool(v: bool, span: &crate::error::Span) -> HirExpr {
    HirExpr { kind: HirExprKind::BoolLiteral(v), span: span.clone(), ty: Type::Bool }
}

fn hir_binary(left: HirExpr, op: HirBinOp, right: HirExpr, span: &crate::error::Span) -> HirExpr {
    HirExpr {
        kind: HirExprKind::Binary { left: Box::new(left), op, right: Box::new(right) },
        span: span.clone(),
        ty: Type::Bool,
    }
}

fn snapshot(builder: &HirFuncBuilder) -> HashMap<StringId, HirLocal> {
    let mut resolved = HashMap::new();
    for scope in &builder.scopes {
        for (&k, &v) in scope {
            resolved.insert(k, v);
        }
    }
    resolved
}
