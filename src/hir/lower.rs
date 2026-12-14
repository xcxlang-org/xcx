use crate::frontend::ast::{Program, Stmt, StmtKind, Type};
use crate::intern::StringId;
use super::hir::{HirFunc, HirParam, HirStmt};
use super::lower_stmt::{HirFuncBuilder, lower_stmt};
use std::collections::HashMap;

pub fn lower_func(
    name: StringId,
    params: &[(Type, StringId)],
    return_type: Option<&Type>,
    body: &[Stmt],
    is_fiber: bool,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
) -> HirFunc {
    lower_func_with_arms(name, params, return_type, body, &[], is_fiber, func_indices, globals)
}

pub fn lower_func_with_arms(
    name: StringId,
    params: &[(Type, StringId)],
    return_type: Option<&Type>,
    body: &[Stmt],
    halt_arms: &[crate::frontend::ast::HaltArm],
    is_fiber: bool,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
) -> HirFunc {
    let mut builder = HirFuncBuilder::new(name, is_fiber);
    builder.return_type = return_type.cloned();

    for (ty, param_name) in params {
        let local = builder.define_local(*param_name, ty.clone(), false);
        builder.params.push(HirParam {
            ty: ty.clone(),
            local,
            name: *param_name,
        });
    }

    let mut body_hir = Vec::new();
    for stmt in body {
        body_hir.extend(lower_stmt(stmt, &mut builder, func_indices, globals));
    }
    builder.body = body_hir;

    let mut lowered_arms: Vec<(u8, Vec<HirStmt>)> = Vec::new();
    for arm in halt_arms {
        let level = match arm.level {
            crate::frontend::ast::HaltLevel::Error => crate::vm::opcode::chunk::HALT_LEVEL_ERROR,
            crate::frontend::ast::HaltLevel::Fatal => crate::vm::opcode::chunk::HALT_LEVEL_FATAL,
            crate::frontend::ast::HaltLevel::Alert => continue,
        };
        let mut arm_hir: Vec<HirStmt> = Vec::new();
        if let Some(bid) = &arm.binding {
            let local = builder.define_local(*bid, Type::String, false);
            arm_hir.push(HirStmt {
                kind: super::hir::HirStmtKind::Assign {
                    local,
                    value: Box::new(super::hir::HirExpr {
                        kind: super::hir::HirExprKind::HaltPayload,
                        span: arm.span.clone(),
                        ty: Type::String,
                    }),
                },
                span: arm.span.clone(),
            });
        }
        for stmt in &arm.body {
            arm_hir.extend(lower_stmt(stmt, &mut builder, func_indices, globals));
        }
        match arm.level {
            crate::frontend::ast::HaltLevel::Fatal => {
                arm_hir.push(HirStmt { kind: super::hir::HirStmtKind::HaltTerminate, span: arm.span.clone() });
            }
            _ => {
                arm_hir.push(HirStmt { kind: super::hir::HirStmtKind::HaltRecover, span: arm.span.clone() });
            }
        }
        lowered_arms.push((level, arm_hir));
    }

    HirFunc {
        name: builder.name,
        params: builder.params,
        return_type: builder.return_type,
        body: builder.body,
        locals: builder.locals,
        branch_groups: builder.branch_groups,
        is_fiber: builder.is_fiber,
        halt_arms: lowered_arms,
    }
}

pub fn lower_program(
    program: &Program,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
) -> HashMap<u32, HirFunc> {
    lower_program_in_scope(program, func_indices, globals, globals.clone())
}

pub(crate) fn lower_program_in_scope(
    program: &Program,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
    mut visible_globals: HashMap<StringId, usize>,
) -> HashMap<u32, HirFunc> {
    let mut funcs = HashMap::new();
    for stmt in &program.stmts {
        match &stmt.kind {
            StmtKind::FunctionDef { name, params, return_type, body } => {
                if let Some(&fid) = func_indices.get(name) {
                    let hir = lower_func(*name, params, return_type.as_deref(), body, false, func_indices, &visible_globals);
                    funcs.insert(fid as u32, hir);
                }
            }
            StmtKind::FiberDef { name, params, return_type, body, halt_arms } => {
                if let Some(&fid) = func_indices.get(name) {
                    let hir = lower_func_with_arms(*name, params, return_type.as_deref(), body, halt_arms, true, func_indices, &visible_globals);
                    funcs.insert(fid as u32, hir);
                }
            }
            _ => add_visible_globals(stmt, globals, &mut visible_globals),
        }
    }
    funcs
}

fn add_visible_globals(
    stmt: &Stmt,
    globals: &HashMap<StringId, usize>,
    visible_globals: &mut HashMap<StringId, usize>,
) {
    match &stmt.kind {
        StmtKind::VarDecl { name, .. } | StmtKind::FiberDecl { name, .. } | StmtKind::DatabaseDecl { name, .. }
        | StmtKind::NetRequestStmt { target: name, .. } => {
            if let Some(&slot) = globals.get(name) {
                visible_globals.insert(*name, slot);
            }
        }
        StmtKind::MultiVarDecl(stmts) => {
            for stmt in stmts {
                add_visible_globals(stmt, globals, visible_globals);
            }
        }
        _ => {}
    }
}
