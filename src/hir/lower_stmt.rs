use crate::frontend::ast::{Stmt, StmtKind, Type};
use crate::intern::StringId;
use crate::frontend::ast::argument::Argument;
use super::hir::{
    HirStmt, HirStmtKind, HirLocal, HirParam, HirLocalDef, HirArgument, HirBranch, HirBranchGroup,
};
use super::lower_expr::lower_expr;
use std::collections::HashMap;

pub struct HirFuncBuilder {
    pub name: StringId,
    pub params: Vec<HirParam>,
    pub return_type: Option<Type>,
    pub body: Vec<HirStmt>,
    pub locals: Vec<HirLocalDef>,
    pub is_fiber: bool,
    pub scopes: Vec<HashMap<StringId, HirLocal>>,
    pub next_local: u32,
    branch: Option<HirBranch>,
    pub branch_groups: Vec<HirBranchGroup>,
}

impl HirFuncBuilder {
    pub fn new(name: StringId, is_fiber: bool) -> Self {
        Self {
            name,
            params: Vec::new(),
            return_type: None,
            body: Vec::new(),
            locals: Vec::new(),
            is_fiber,
            scopes: vec![HashMap::new()],
            next_local: 0,
            branch: None,
            branch_groups: Vec::new(),
        }
    }

    pub fn enter_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub fn exit_scope(&mut self) {
        self.scopes.pop();
    }

    pub(super) fn define_branch_group(&mut self, arm_count: usize) -> usize {
        let group = self.branch_groups.len();
        self.branch_groups.push(HirBranchGroup { parent: self.branch, arm_count });
        group
    }

    pub(super) fn enter_branch(&mut self, branch: HirBranch) -> Option<HirBranch> {
        self.enter_scope();
        self.branch.replace(branch)
    }

    pub(super) fn exit_branch(&mut self, parent: Option<HirBranch>) {
        self.exit_scope();
        self.branch = parent;
    }

    pub fn lookup_local(&self, name: &StringId) -> Option<HirLocal> {
        for scope in self.scopes.iter().rev() {
            if let Some(&local) = scope.get(name) {
                return Some(local);
            }
        }
        None
    }

    pub fn define_local(&mut self, name: StringId, ty: Type, is_const: bool) -> HirLocal {
        let local = self.next_local;
        self.next_local += 1;
        self.locals.push(HirLocalDef { name, ty, is_const, branch: self.branch });
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, local);
        }
        local
    }
}

fn lower_arg(
    arg: &Argument,
    builder: &HirFuncBuilder,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
) -> HirArgument {
    let mut resolved_locals = HashMap::new();
    for scope in &builder.scopes {
        for (&k, &v) in scope {
            resolved_locals.insert(k, v);
        }
    }
    match arg {
        Argument::Positional(expr) => {
            HirArgument::Positional(lower_expr(expr, &resolved_locals, func_indices, globals))
        }
        Argument::Named(name, expr) => {
            HirArgument::Named(*name, lower_expr(expr, &resolved_locals, func_indices, globals))
        }
    }
}

pub fn lower_stmt(
    stmt: &Stmt,
    builder: &mut HirFuncBuilder,
    func_indices: &HashMap<StringId, usize>,
    globals: &HashMap<StringId, usize>,
) -> Vec<HirStmt> {
    let mut resolved_locals = HashMap::new();
    for scope in &builder.scopes {
        for (&k, &v) in scope {
            resolved_locals.insert(k, v);
        }
    }

    let kind = match &stmt.kind {
        StmtKind::VarDecl { is_const, ty, name, value } => {
            let local = builder.define_local(*name, *ty.clone(), *is_const);
            let val_hir = value.as_ref().map(|v| {
                Box::new(lower_expr(v, &resolved_locals, func_indices, globals))
            });
            HirStmtKind::VarDecl { local, value: val_hir }
        }
        StmtKind::MultiVarDecl(stmts) => {
            let mut result = Vec::new();
            for s in stmts {
                result.extend(lower_stmt(s, builder, func_indices, globals));
            }
            return result;
        }
        StmtKind::Print(expr) => {
            HirStmtKind::Print(Box::new(lower_expr(expr, &resolved_locals, func_indices, globals)))
        }
        StmtKind::TerminalWrite(expr) => {
            HirStmtKind::TerminalWrite(Box::new(lower_expr(expr, &resolved_locals, func_indices, globals)))
        }
        StmtKind::Input(name, ty) => {
            let local = builder.lookup_local(name).unwrap_or_else(|| {
                builder.define_local(*name, *ty.clone(), false)
            });
            HirStmtKind::Input(local, ty.clone())
        }
        StmtKind::ExprStmt(expr) => {
            HirStmtKind::ExprStmt(Box::new(lower_expr(expr, &resolved_locals, func_indices, globals)))
        }
        StmtKind::If { condition, then_branch, else_ifs, else_branch } => {
            let group = builder.define_branch_group(1 + else_ifs.len() + usize::from(else_branch.is_some()));
            let parent = builder.enter_branch(HirBranch { group, arm: 0 });
            let mut then_hir = Vec::new();
            for s in then_branch {
                then_hir.extend(lower_stmt(s, builder, func_indices, globals));
            }
            builder.exit_branch(parent);

            let mut else_ifs_hir = Vec::new();
            for (index, (cond, branch)) in else_ifs.iter().enumerate() {
                let parent = builder.enter_branch(HirBranch { group, arm: index + 1 });
                let cond_hir = Box::new(lower_expr(cond, &resolved_locals, func_indices, globals));
                let mut branch_hir = Vec::new();
                for s in branch {
                    branch_hir.extend(lower_stmt(s, builder, func_indices, globals));
                }
                else_ifs_hir.push((cond_hir, branch_hir));
                builder.exit_branch(parent);
            }

            let else_hir = else_branch.as_ref().map(|branch| {
                let parent = builder.enter_branch(HirBranch { group, arm: else_ifs.len() + 1 });
                let mut branch_hir = Vec::new();
                for s in branch {
                    branch_hir.extend(lower_stmt(s, builder, func_indices, globals));
                }
                builder.exit_branch(parent);
                branch_hir
            });

            HirStmtKind::If {
                group,
                condition: Box::new(lower_expr(condition, &resolved_locals, func_indices, globals)),
                then_branch: then_hir,
                else_ifs: else_ifs_hir,
                else_branch: else_hir,
            }
        }
        StmtKind::While { condition, body } => {
            builder.enter_scope();
            let mut body_hir = Vec::new();
            for s in body {
                body_hir.extend(lower_stmt(s, builder, func_indices, globals));
            }
            builder.exit_scope();

            HirStmtKind::While {
                condition: Box::new(lower_expr(condition, &resolved_locals, func_indices, globals)),
                body: body_hir,
            }
        }
        StmtKind::Match { value, arms, else_arm, target, value_ty } => {
            return super::lower_match::lower_match(
                value, arms, else_arm, target, value_ty, &stmt.span, builder, func_indices, globals,
            );
        }
        StmtKind::For { var_name, value_name, start, end, step, body, iter_type } => {
            builder.enter_scope();
            let key_ty = if *iter_type == crate::frontend::ast::stmt::ForIterType::KeyValue {
                Type::String
            } else {
                Type::Int
            };
            let loop_local = builder.define_local(*var_name, key_ty, false);
            let value_local = value_name.map(|vn| builder.define_local(vn, Type::Int, false));
            let mut body_hir = Vec::new();
            for s in body {
                body_hir.extend(lower_stmt(s, builder, func_indices, globals));
            }
            builder.exit_scope();

            HirStmtKind::For {
                local: loop_local,
                value_local,
                start: Box::new(lower_expr(start, &resolved_locals, func_indices, globals)),
                end: Box::new(lower_expr(end, &resolved_locals, func_indices, globals)),
                step: step.as_ref().map(|s| Box::new(lower_expr(s, &resolved_locals, func_indices, globals))),
                body: body_hir,
                iter_type: *iter_type,
            }
        }
        StmtKind::Break => HirStmtKind::Break,
        StmtKind::Continue => HirStmtKind::Continue,
        StmtKind::Assign { name, value } => {
            let val_hir = lower_expr(value, &resolved_locals, func_indices, globals);
            if let Some(local) = builder.lookup_local(name) {
                HirStmtKind::Assign { local, value: Box::new(val_hir) }
            } else {
                HirStmtKind::AssignGlobal { name: *name, value: Box::new(val_hir) }
            }
        }
        StmtKind::Halt { level, message, code } => HirStmtKind::Halt {
            level: level.clone(),
            message: Box::new(lower_expr(message, &resolved_locals, func_indices, globals)),
            code: code.as_ref().map(|c| Box::new(lower_expr(c, &resolved_locals, func_indices, globals))),
        },
        StmtKind::Return(expr) => {
            let val_hir = expr.as_ref().map(|e| {
                Box::new(lower_expr(e, &resolved_locals, func_indices, globals))
            });
            HirStmtKind::Return(val_hir)
        }
        StmtKind::FunctionCallStmt { name, args } => HirStmtKind::FunctionCallStmt {
            name: *name,
            args: args.iter().map(|a| lower_arg(a, builder, func_indices, globals)).collect(),
        },
        StmtKind::Include { path, alias } => HirStmtKind::Include {
            path: *path,
            alias: *alias,
        },
        StmtKind::JsonBind { json, path, target } => {
            let json_hir = lower_expr(json, &resolved_locals, func_indices, globals);
            let path_hir = lower_expr(path, &resolved_locals, func_indices, globals);
            if let Some(local) = builder.lookup_local(target) {
                HirStmtKind::JsonBind {
                    json: Box::new(json_hir),
                    path: Box::new(path_hir),
                    target: local,
                }
            } else {
                HirStmtKind::JsonBindGlobal {
                    json: Box::new(json_hir),
                    path: Box::new(path_hir),
                    target: *target,
                }
            }
        }
        StmtKind::JsonInject { json, mapping, table } => {
            let json_hir = lower_expr(json, &resolved_locals, func_indices, globals);
            let mapping_hir = lower_expr(mapping, &resolved_locals, func_indices, globals);
            if let Some(local) = builder.lookup_local(table) {
                HirStmtKind::JsonInjectLocal {
                    json: Box::new(json_hir),
                    mapping: Box::new(mapping_hir),
                    table: local,
                }
            } else {
                HirStmtKind::JsonInject {
                    json: Box::new(json_hir),
                    mapping: Box::new(mapping_hir),
                    table: *table,
                }
            }
        }
        StmtKind::Yield { value, target } => {
            if target.is_none() {
                if let crate::frontend::ast::ExprKind::As { expr: inner, name } = &value.kind {
                    let inner_hir = lower_expr(inner, &resolved_locals, func_indices, globals);
                    let ty = inner_hir.ty.clone();
                    if builder.lookup_local(name).is_none() {
                        builder.define_local(*name, ty, false);
                    }
                    return vec![HirStmt {
                        kind: HirStmtKind::Yield {
                            value: Box::new(inner_hir),
                            target: Some(*name),
                        },
                        span: stmt.span.clone(),
                    }];
                }
            }
            HirStmtKind::Yield {
                value: Box::new(lower_expr(value, &resolved_locals, func_indices, globals)),
                target: *target,
            }
        }
        StmtKind::YieldFrom(expr) => {
            HirStmtKind::YieldFrom(Box::new(lower_expr(expr, &resolved_locals, func_indices, globals)))
        }
        StmtKind::YieldVoid => HirStmtKind::YieldVoid,
        StmtKind::DatabaseDecl { name, fields } => {
            let fields_hir = fields
                .iter()
                .map(|(k, e)| (*k, Box::new(lower_expr(e, &resolved_locals, func_indices, globals))))
                .collect();
            HirStmtKind::DatabaseDecl {
                name: *name,
                fields: fields_hir,
            }
        }
        StmtKind::NetRequestStmt { method, url, headers, body, timeout, binary, target } => {
            let method_hir = lower_expr(method, &resolved_locals, func_indices, globals);
            let url_hir = lower_expr(url, &resolved_locals, func_indices, globals);
            let headers_hir = headers.as_ref().map(|h| Box::new(lower_expr(h, &resolved_locals, func_indices, globals)));
            let body_hir = body.as_ref().map(|b| Box::new(lower_expr(b, &resolved_locals, func_indices, globals)));
            let timeout_hir = timeout.as_ref().map(|t| Box::new(lower_expr(t, &resolved_locals, func_indices, globals)));
            let binary_hir = binary.as_ref().map(|b| Box::new(lower_expr(b, &resolved_locals, func_indices, globals)));

            let local = builder.lookup_local(target).or_else(|| {
                (!globals.contains_key(target)).then(|| builder.define_local(*target, Type::Json, false))
            });
            if let Some(local) = local {
                HirStmtKind::NetRequestStmt {
                    method: Box::new(method_hir),
                    url: Box::new(url_hir),
                    headers: headers_hir,
                    body: body_hir,
                    timeout: timeout_hir,
                    binary: binary_hir,
                    target: local,
                }
            } else {
                HirStmtKind::NetRequestStmtGlobal {
                    method: Box::new(method_hir),
                    url: Box::new(url_hir),
                    headers: headers_hir,
                    body: body_hir,
                    timeout: timeout_hir,
                    binary: binary_hir,
                    target: *target,
                }
            }
        }
        StmtKind::Serve { name, port, host, workers, max_body, routes, before, route_hooks } => {
            let port_hir = lower_expr(port, &resolved_locals, func_indices, globals);
            let host_hir = host.as_ref().map(|h| Box::new(lower_expr(h, &resolved_locals, func_indices, globals)));
            let workers_hir = workers.as_ref().map(|w| Box::new(lower_expr(w, &resolved_locals, func_indices, globals)));
            let max_body_hir = max_body.as_ref().map(|m| Box::new(lower_expr(m, &resolved_locals, func_indices, globals)));
            let routes_hir = lower_expr(routes, &resolved_locals, func_indices, globals);

            let resolve_hook = |id: &StringId| -> u32 {
                func_indices.get(id).copied().unwrap_or(0) as u32
            };
            let before_funcs = match before {
                Some(b) => collect_hook_funcs(b, &resolve_hook),
                None => Vec::new(),
            };
            let route_hooks_resolved = route_hooks.iter().map(|(key, hooks)| {
                (key.clone(), hooks.iter().map(resolve_hook).collect())
            }).collect();

            HirStmtKind::Serve {
                name: *name,
                port: Box::new(port_hir),
                host: host_hir,
                workers: workers_hir,
                max_body: max_body_hir,
                routes: Box::new(routes_hir),
                before_funcs,
                route_hooks: route_hooks_resolved,
            }
        }
        StmtKind::Wait(expr) => {
            HirStmtKind::Wait(Box::new(lower_expr(expr, &resolved_locals, func_indices, globals)))
        }
        StmtKind::FiberDecl { inner_type, name, fiber_name, args } => {
            let local = builder.define_local(*name, Type::Fiber((*inner_type).clone()), false);
            let args_hir = args.iter().map(|a| lower_arg(a, builder, func_indices, globals)).collect();
            HirStmtKind::FiberDecl {
                inner_type: inner_type.clone(),
                target: local,
                fiber_name: *fiber_name,
                args: args_hir,
            }
        }
        StmtKind::FunctionDef { .. } | StmtKind::FiberDef { .. } => {
            return Vec::new();
        }
    };

    vec![HirStmt {
        kind,
        span: stmt.span.clone(),
    }]
}


fn collect_hook_funcs(expr: &crate::frontend::ast::Expr, resolve: &dyn Fn(&StringId) -> u32) -> Vec<u32> {
    match &expr.kind {
        crate::frontend::ast::ExprKind::ArrayLiteral { elements } => {
            elements.iter().filter_map(|e| match &e.kind {
                crate::frontend::ast::ExprKind::Identifier(id) => Some(resolve(id)),
                _ => None,
            }).collect()
        }
        crate::frontend::ast::ExprKind::Identifier(id) => vec![resolve(id)],
        _ => Vec::new(),
    }
}
