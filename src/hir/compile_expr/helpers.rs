use crate::compiler::FunctionCompiler;
use crate::hir::hir::{HirExpr, HirExprKind, HirLocal, LAMBDA_LOCAL_OFFSET};
use crate::intern::StringId;
use std::collections::HashMap;

thread_local! {
    pub(crate) static HIR_CAPTURE_MAP: std::cell::RefCell<std::collections::HashMap<u32, crate::intern::StringId>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn init_capture_map(compiler: &FunctionCompiler) {
    let map = compiler.hir_locals.iter().enumerate()
        .map(|(index, local)| (index as HirLocal, local.name)).collect();
    HIR_CAPTURE_MAP.with(|c| {
        *c.borrow_mut() = map;
    });
}

pub(super) fn lambda_outer_names() -> HashMap<HirLocal, StringId> {
    HIR_CAPTURE_MAP.with(|map| map.borrow().iter()
        .map(|(&local, &name)| (local + LAMBDA_LOCAL_OFFSET, name)).collect())
}

#[derive(Clone, Copy)]
pub(super) struct HirCapture {
    pub name: StringId,
    local: Option<HirLocal>,
}

impl HirCapture {
    pub fn source_in(self, compiler: &mut FunctionCompiler, offset: HirLocal) -> Option<usize> {
        if let Some(local) = self.local.and_then(|local| local.checked_sub(offset)) {
            if compiler.hir_locals.get(local as usize).is_some() {
                return Some(compiler.hir_slot(local));
            }
        }
        compiler.lookup_local(&self.name)
    }
}

pub(super) fn collect_captures_hir(
    expr: &HirExpr,
    parent_locals: &std::collections::HashMap<crate::intern::StringId, usize>,
    local_idx_to_name: &std::collections::HashMap<u32, crate::intern::StringId>,
    out: &mut Vec<HirCapture>,
) {
    match &expr.kind {
        HirExprKind::Global(name) if parent_locals.contains_key(name) && !out.iter().any(|capture| capture.name == *name) => {
            out.push(HirCapture { name: *name, local: None });
        }
        HirExprKind::Local(id) => {
            if let Some(&name) = local_idx_to_name.get(id) {
                if parent_locals.contains_key(&name) && !out.iter().any(|capture| capture.name == name) {
                    out.push(HirCapture { name, local: Some(*id) });
                }
            }
        }
        HirExprKind::Binary { left, right, .. } => {
            collect_captures_hir(left, parent_locals, local_idx_to_name, out);
            collect_captures_hir(right, parent_locals, local_idx_to_name, out);
        }
        HirExprKind::Unary { right, .. } => {
            collect_captures_hir(right, parent_locals, local_idx_to_name, out);
        }
        HirExprKind::FunctionCall { args, .. } => {
            for arg in args {
                collect_captures_hir(arg.expr(), parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::MethodCall { receiver, args, .. } => {
            collect_captures_hir(receiver, parent_locals, local_idx_to_name, out);
            for arg in args {
                collect_captures_hir(arg.expr(), parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::SetLiteral { elements, range, .. } => {
            for e in elements {
                collect_captures_hir(e, parent_locals, local_idx_to_name, out);
            }
            if let Some(r) = range {
                collect_captures_hir(&r.start, parent_locals, local_idx_to_name, out);
                collect_captures_hir(&r.end, parent_locals, local_idx_to_name, out);
                if let Some(s) = &r.step {
                    collect_captures_hir(s, parent_locals, local_idx_to_name, out);
                }
            }
        }
        HirExprKind::ArrayLiteral { elements } => {
            for e in elements {
                collect_captures_hir(e, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::ArrayOrSetLiteral { elements } => {
            for e in elements {
                collect_captures_hir(e, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::RandomChoice { set } => {
            collect_captures_hir(set, parent_locals, local_idx_to_name, out);
        }
        HirExprKind::RandomInt { min, max, step } => {
            collect_captures_hir(min, parent_locals, local_idx_to_name, out);
            collect_captures_hir(max, parent_locals, local_idx_to_name, out);
            if let Some(s) = step {
                collect_captures_hir(s, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::RandomFloat { min, max, step } => {
            collect_captures_hir(min, parent_locals, local_idx_to_name, out);
            collect_captures_hir(max, parent_locals, local_idx_to_name, out);
            if let Some(s) = step {
                collect_captures_hir(s, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::MapLiteral { elements, .. } => {
            for (k, v) in elements {
                collect_captures_hir(k, parent_locals, local_idx_to_name, out);
                collect_captures_hir(v, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::TableLiteral { rows, .. } => {
            for row in rows {
                for e in row {
                    collect_captures_hir(e, parent_locals, local_idx_to_name, out);
                }
            }
        }
        HirExprKind::DatabaseLiteral(elements) => {
            for (_, e) in elements {
                collect_captures_hir(e, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::MailLiteral { fields, .. } => {
            for (_, value) in fields { collect_captures_hir(value, parent_locals, local_idx_to_name, out); }
        }
        HirExprKind::MailSend { receiver, fields } => {
            collect_captures_hir(receiver, parent_locals, local_idx_to_name, out);
            for (_, value) in fields { collect_captures_hir(value, parent_locals, local_idx_to_name, out); }
        }
        HirExprKind::Index { receiver, index } => {
            collect_captures_hir(receiver, parent_locals, local_idx_to_name, out);
            collect_captures_hir(index, parent_locals, local_idx_to_name, out);
        }
        HirExprKind::MemberAccess { receiver, .. } => {
            collect_captures_hir(receiver, parent_locals, local_idx_to_name, out);
        }
        HirExprKind::TerminalCommand(_, args) => {
            for e in args {
                collect_captures_hir(e, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::Lambda { body, .. } => {
            collect_captures_hir(body, parent_locals, local_idx_to_name, out);
        }
        HirExprKind::Tuple(elements) => {
            for e in elements {
                collect_captures_hir(e, parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::ModuleCall { args, .. } => {
            for arg in args {
                collect_captures_hir(arg.expr(), parent_locals, local_idx_to_name, out);
            }
        }
        HirExprKind::As { expr, .. } => {
            collect_captures_hir(expr, parent_locals, local_idx_to_name, out);
        }
        HirExprKind::Yield(expr) => {
            collect_captures_hir(expr, parent_locals, local_idx_to_name, out);
        }
        _ => {}
    }
}
