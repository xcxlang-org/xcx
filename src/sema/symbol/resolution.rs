use crate::frontend::ast::{Stmt, StmtKind, Type};
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::check::checker::{Checker, FunctionSignature};

impl<'a> Checker<'a> {
    pub(crate) fn pre_scan_stmts(&mut self, stmts: &[Stmt], symbols: &mut SymbolTable<'_>) {
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::FunctionDef { name, params, return_type, body } => {
                    let name_str = self.interner.lookup(*name).trim().to_string();
                    let param_types = params.iter().map(|(ty, _)| ty.clone()).collect();
                    let sig = FunctionSignature {
                        params: param_types,
                        return_type: return_type.as_ref().map(|t| *t.clone()),
                        is_fiber: false,
                    };
                    self.functions.insert(name_str.clone(), sig);
                    symbols.define(name_str, Type::Unknown, false);
                    self.pre_scan_stmts(body, symbols);
                }
                StmtKind::FiberDef { name, params, return_type, body, .. } => {
                    let name_str = self.interner.lookup(*name).trim().to_string();
                    let param_types = params.iter().map(|(ty, _)| ty.clone()).collect();
                    let sig = FunctionSignature {
                        params: param_types,
                        return_type: return_type.as_ref().map(|t| *t.clone()),
                        is_fiber: true,
                    };
                    self.functions.insert(name_str.clone(), sig);
                    let var_type = Type::Fiber(return_type.clone());
                    symbols.define(name_str, var_type, false);
                    self.pre_scan_stmts(body, symbols);
                }
                StmtKind::If { then_branch, else_ifs, else_branch, .. } => {
                    self.pre_scan_stmts(then_branch, symbols);
                    for (_, branch) in else_ifs {
                        self.pre_scan_stmts(branch, symbols);
                    }
                    if let Some(branch) = else_branch {
                        self.pre_scan_stmts(branch, symbols);
                    }
                }
                StmtKind::Match { arms, else_arm, .. } => {
                    for arm in arms {
                        self.pre_scan_stmts(&arm.body, symbols);
                    }
                    if let Some(body) = else_arm {
                        self.pre_scan_stmts(body, symbols);
                    }
                }
                StmtKind::While { body, .. } => {
                    self.pre_scan_stmts(body, symbols);
                }
                StmtKind::For { body, .. } => {
                    self.pre_scan_stmts(body, symbols);
                }
                StmtKind::MultiVarDecl(stmts) => {
                    self.pre_scan_stmts(stmts, symbols);
                }
                _ => {}
            }
        }
    }
}
