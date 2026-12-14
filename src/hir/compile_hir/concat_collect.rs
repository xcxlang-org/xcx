pub(super) fn collect_hir_concat_local<'a>(
    expr: &'a crate::hir::hir::HirExpr,
    local: crate::hir::hir::HirLocal,
    args: &mut Vec<&'a crate::hir::hir::HirExpr>,
) -> bool {
    match &expr.kind {
        crate::hir::hir::HirExprKind::Binary { left, op, right } if *op == crate::hir::hir::HirBinOp::Add => {
            args.push(right);
            collect_hir_concat_local(left, local, args)
        }
        crate::hir::hir::HirExprKind::Local(l) if *l == local => true,
        _ => false,
    }
}

pub(super) fn collect_hir_concat_global<'a>(
    expr: &'a crate::hir::hir::HirExpr,
    name: crate::intern::StringId,
    args: &mut Vec<&'a crate::hir::hir::HirExpr>,
) -> bool {
    match &expr.kind {
        crate::hir::hir::HirExprKind::Binary { left, op, right } if *op == crate::hir::hir::HirBinOp::Add => {
            args.push(right);
            collect_hir_concat_global(left, name, args)
        }
        crate::hir::hir::HirExprKind::Global(n) if *n == name => true,
        _ => false,
    }
}

pub(super) fn hir_expr_contains_local(expr: &crate::hir::hir::HirExpr, local: crate::hir::hir::HirLocal) -> bool {
    match &expr.kind {
        crate::hir::hir::HirExprKind::Local(l) => *l == local,
        crate::hir::hir::HirExprKind::Binary { left, right, .. } => {
            hir_expr_contains_local(left, local) || hir_expr_contains_local(right, local)
        }
        crate::hir::hir::HirExprKind::Unary { right, .. } => hir_expr_contains_local(right, local),
        crate::hir::hir::HirExprKind::ArrayLiteral { elements } | crate::hir::hir::HirExprKind::ArrayOrSetLiteral { elements } => {
            elements.iter().any(|e| hir_expr_contains_local(e, local))
        }
        crate::hir::hir::HirExprKind::SetLiteral { elements, range, .. } => {
            elements.iter().any(|e| hir_expr_contains_local(e, local)) ||
            range.as_ref().map_or(false, |r| {
                hir_expr_contains_local(&r.start, local) ||
                hir_expr_contains_local(&r.end, local) ||
                r.step.as_ref().map_or(false, |s| hir_expr_contains_local(s, local))
            })
        }
        crate::hir::hir::HirExprKind::MapLiteral { elements, .. } => {
            elements.iter().any(|(k, v)| hir_expr_contains_local(k, local) || hir_expr_contains_local(v, local))
        }
        crate::hir::hir::HirExprKind::TableLiteral { rows, .. } => {
            rows.iter().any(|row| row.iter().any(|e| hir_expr_contains_local(e, local)))
        }
        crate::hir::hir::HirExprKind::DatabaseLiteral(fields) => {
            fields.iter().any(|(_, e)| hir_expr_contains_local(e, local))
        }
        crate::hir::hir::HirExprKind::MailLiteral { fields, .. } => {
            fields.iter().any(|(_, value)| hir_expr_contains_local(value, local))
        }
        crate::hir::hir::HirExprKind::MailSend { receiver, fields } => {
            hir_expr_contains_local(receiver, local) || fields.iter().any(|(_, value)| hir_expr_contains_local(value, local))
        }
        crate::hir::hir::HirExprKind::FunctionCall { args, .. } | crate::hir::hir::HirExprKind::MethodCall { args, .. } | crate::hir::hir::HirExprKind::ModuleCall { args, .. } => {
            args.iter().any(|arg| hir_expr_contains_local(arg.expr(), local))
        }
        crate::hir::hir::HirExprKind::Index { receiver, index } => {
            hir_expr_contains_local(receiver, local) || hir_expr_contains_local(index, local)
        }
        crate::hir::hir::HirExprKind::MemberAccess { receiver, .. } => {
            hir_expr_contains_local(receiver, local)
        }
        crate::hir::hir::HirExprKind::TerminalCommand(_, args) => {
            args.iter().any(|e| hir_expr_contains_local(e, local))
        }
        crate::hir::hir::HirExprKind::Lambda { body, .. } => {
            hir_expr_contains_local(body, local)
        }
        crate::hir::hir::HirExprKind::Tuple(elements) => {
            elements.iter().any(|e| hir_expr_contains_local(e, local))
        }
        crate::hir::hir::HirExprKind::As { expr, .. } | crate::hir::hir::HirExprKind::Yield(expr) => {
            hir_expr_contains_local(expr, local)
        }
        _ => false,
    }
}

pub(super) fn hir_expr_contains_global(expr: &crate::hir::hir::HirExpr, name: crate::intern::StringId) -> bool {
    match &expr.kind {
        crate::hir::hir::HirExprKind::Global(n) => *n == name,
        crate::hir::hir::HirExprKind::Binary { left, right, .. } => {
            hir_expr_contains_global(left, name) || hir_expr_contains_global(right, name)
        }
        crate::hir::hir::HirExprKind::Unary { right, .. } => hir_expr_contains_global(right, name),
        crate::hir::hir::HirExprKind::ArrayLiteral { elements } | crate::hir::hir::HirExprKind::ArrayOrSetLiteral { elements } => {
            elements.iter().any(|e| hir_expr_contains_global(e, name))
        }
        crate::hir::hir::HirExprKind::SetLiteral { elements, range, .. } => {
            elements.iter().any(|e| hir_expr_contains_global(e, name)) ||
            range.as_ref().map_or(false, |r| {
                hir_expr_contains_global(&r.start, name) ||
                hir_expr_contains_global(&r.end, name) ||
                r.step.as_ref().map_or(false, |s| hir_expr_contains_global(s, name))
            })
        }
        crate::hir::hir::HirExprKind::MapLiteral { elements, .. } => {
            elements.iter().any(|(k, v)| hir_expr_contains_global(k, name) || hir_expr_contains_global(v, name))
        }
        crate::hir::hir::HirExprKind::TableLiteral { rows, .. } => {
            rows.iter().any(|row| row.iter().any(|e| hir_expr_contains_global(e, name)))
        }
        crate::hir::hir::HirExprKind::DatabaseLiteral(fields) => {
            fields.iter().any(|(_, e)| hir_expr_contains_global(e, name))
        }
        crate::hir::hir::HirExprKind::MailLiteral { fields, .. } => {
            fields.iter().any(|(_, value)| hir_expr_contains_global(value, name))
        }
        crate::hir::hir::HirExprKind::MailSend { receiver, fields } => {
            hir_expr_contains_global(receiver, name) || fields.iter().any(|(_, value)| hir_expr_contains_global(value, name))
        }
        crate::hir::hir::HirExprKind::FunctionCall { args, .. } | crate::hir::hir::HirExprKind::MethodCall { args, .. } | crate::hir::hir::HirExprKind::ModuleCall { args, .. } => {
            args.iter().any(|arg| hir_expr_contains_global(arg.expr(), name))
        }
        crate::hir::hir::HirExprKind::Index { receiver, index } => {
            hir_expr_contains_global(receiver, name) || hir_expr_contains_global(index, name)
        }
        crate::hir::hir::HirExprKind::MemberAccess { receiver, .. } => {
            hir_expr_contains_global(receiver, name)
        }
        crate::hir::hir::HirExprKind::TerminalCommand(_, args) => {
            args.iter().any(|e| hir_expr_contains_global(e, name))
        }
        crate::hir::hir::HirExprKind::Lambda { body, .. } => {
            hir_expr_contains_global(body, name)
        }
        crate::hir::hir::HirExprKind::Tuple(elements) => {
            elements.iter().any(|e| hir_expr_contains_global(e, name))
        }
        crate::hir::hir::HirExprKind::As { expr, .. } | crate::hir::hir::HirExprKind::Yield(expr) => {
            hir_expr_contains_global(expr, name)
        }
        _ => false,
    }
}
