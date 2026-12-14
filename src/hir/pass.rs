use std::borrow::Cow;
use std::collections::HashMap;

use crate::intern::{Interner, StringId};
use crate::sema::types::Type;

use super::hir::{HirArgument, HirBranch, HirBranchGroup, HirExpr, HirExprKind, HirFunc, HirLocalDef, HirStmt, HirStmtKind};
use super::inline_policy::{calculate_func_cost, should_inline};

pub fn run_inliner_pass(funcs: &mut HashMap<u32, HirFunc>, interner: &Interner) {
    let rounds = InlinePlan::new(funcs, interner).rounds;
    for round in rounds {
        funcs.extend(round.into_iter().map(|(id, version)| (id, version.function)));
    }
}

pub(crate) struct InlinePlan<'a> {
    original: &'a HashMap<u32, HirFunc>,
    function_indices: HashMap<StringId, u32>,
    original_costs: HashMap<u32, usize>,
    where_method: Option<StringId>,
    rounds: Vec<HashMap<u32, InlineVersion>>,
}

struct InlineVersion {
    function: HirFunc,
    added_cost: usize,
    site_count: usize,
}

impl<'a> InlinePlan<'a> {
    pub(crate) fn new(original: &'a HashMap<u32, HirFunc>, interner: &Interner) -> Self {
        let mut plan = Self {
            original,
            function_indices: original.iter().map(|(&id, function)| (function.name, id)).collect(),
            original_costs: original.iter().map(|(&id, function)| (id, calculate_func_cost(function))).collect(),
            where_method: interner.get_id("where"),
            rounds: Vec::new(),
        };
        for depth in 0..3 {
            let round: HashMap<_, _> = original.keys().filter_map(|&id| {
                let (caller, _) = plan.function_at(id, depth);
                plan.expand(caller, depth, None).map(|version| (id, version))
            }).collect();
            if round.is_empty() {
                break;
            }
            plan.rounds.push(round);
        }
        plan
    }

    pub(crate) fn full(&self, id: u32) -> Option<&HirFunc> {
        self.rounds.iter().rev().find_map(|round| round.get(&id)).map(|version| &version.function)
    }

    pub(crate) fn select_fitting_sites<E>(
        &self,
        id: u32,
        mut fits: impl FnMut(&HirFunc) -> Result<bool, E>,
    ) -> Result<Cow<'_, HirFunc>, E> {
        let mut function = Cow::Borrowed(&self.original[&id]);
        for depth in 0..self.rounds.len() {
            let Some(proposal) = self.expand(&function, depth, None) else {
                continue;
            };
            let mut selected = vec![false; proposal.site_count];
            let mut pending = vec![(0..proposal.site_count, Some(proposal))];
            let mut accepted = None;

            while let Some((sites, proposal)) = pending.pop() {
                selected[sites.clone()].fill(true);
                let candidate = proposal.unwrap_or_else(|| {
                    self.expand(&function, depth, Some(&selected)).expect("selected inline sites must exist")
                });
                if fits(&candidate.function)? {
                    accepted = Some(candidate.function);
                } else {
                    selected[sites.clone()].fill(false);
                    if sites.len() > 1 {
                        let middle = sites.start + sites.len() / 2;
                        pending.push((middle..sites.end, None));
                        pending.push((sites.start..middle, None));
                    }
                }
            }
            if let Some(accepted) = accepted {
                function = Cow::Owned(accepted);
            }
        }
        Ok(function)
    }

    fn function_at(&self, id: u32, depth: usize) -> (&HirFunc, usize) {
        let mut function = &self.original[&id];
        let mut cost = self.original_costs[&id];
        for version in self.rounds[..depth].iter().filter_map(|round| round.get(&id)) {
            function = &version.function;
            cost += version.added_cost;
        }
        (function, cost)
    }

    fn expand(&self, caller: &HirFunc, depth: usize, selected: Option<&[bool]>) -> Option<InlineVersion> {
        let mut inliner = Inliner {
            plan: self,
            caller,
            depth,
            next_local: caller.locals.len() as u32,
            new_locals: Vec::new(),
            branch: None,
            new_branch_groups: Vec::new(),
            added_cost: 0,
            site_count: 0,
            selected,
            changed: false,
        };
        let mut body = caller.body.clone();
        inliner.inline_block(&mut body, false);
        if !inliner.changed {
            return None;
        }
        let mut function = caller.clone();
        function.body = body;
        function.locals.extend(inliner.new_locals);
        function.branch_groups.extend(inliner.new_branch_groups);
        Some(InlineVersion { function, added_cost: inliner.added_cost, site_count: inliner.site_count })
    }
}

struct Inliner<'a, 'program> {
    plan: &'a InlinePlan<'program>,
    caller: &'a HirFunc,
    depth: usize,
    next_local: u32,
    new_locals: Vec<HirLocalDef>,
    branch: Option<HirBranch>,
    new_branch_groups: Vec<HirBranchGroup>,
    added_cost: usize,
    site_count: usize,
    selected: Option<&'a [bool]>,
    changed: bool,
}

impl Inliner<'_, '_> {
    fn inline_call(
        &mut self,
        name: StringId,
        arguments: &[HirArgument],
        in_loop: bool,
    ) -> Option<(Vec<HirStmt>, Option<Type>)> {
        let &id = self.plan.function_indices.get(&name)?;
        let (callee, callee_cost) = self.plan.function_at(id, self.depth);
        if !should_inline(callee, self.caller, self.depth, in_loop, callee_cost) {
            return None;
        }
        let site = self.site_count;
        self.site_count += 1;
        if self.selected.is_some_and(|selected| !selected[site]) {
            return None;
        }

        let first_group = self.caller.branch_groups.len() + self.new_branch_groups.len();
        let relocate = |branch: Option<HirBranch>| {
            branch.map(|branch| HirBranch { group: first_group + branch.group, arm: branch.arm }).or(self.branch)
        };
        let statements = super::inline::inline_call_site(callee, arguments, self.next_local, first_group);
        self.new_locals.extend(callee.locals.iter().cloned().map(|mut local| {
            local.branch = relocate(local.branch);
            local
        }));
        self.new_branch_groups.extend(callee.branch_groups.iter().map(|group| HirBranchGroup {
            parent: relocate(group.parent),
            arm_count: group.arm_count,
        }));
        self.next_local += callee.locals.len() as u32;
        self.added_cost += callee_cost + callee.params.len();
        self.changed = true;
        Some((statements, callee.return_type.clone()))
    }

    fn inline_block(&mut self, statements: &mut [HirStmt], in_loop: bool) {
        for statement in statements {
            self.inline_statement(statement, in_loop);
        }
    }

    fn inline_branch(&mut self, branch: HirBranch, statements: &mut [HirStmt], in_loop: bool) {
        let parent = self.branch.replace(branch);
        self.inline_block(statements, in_loop);
        self.branch = parent;
    }

    fn inline_statement(&mut self, statement: &mut HirStmt, in_loop: bool) {
        match &mut statement.kind {
            HirStmtKind::ExprStmt(expression)
            | HirStmtKind::Assign { value: expression, .. }
            | HirStmtKind::AssignGlobal { value: expression, .. }
            | HirStmtKind::Print(expression)
            | HirStmtKind::TerminalWrite(expression)
            | HirStmtKind::Wait(expression)
            | HirStmtKind::Yield { value: expression, .. }
            | HirStmtKind::YieldFrom(expression) => self.inline_expression(expression, in_loop),
            HirStmtKind::VarDecl { value, .. } | HirStmtKind::Return(value) => {
                if let Some(expression) = value {
                    self.inline_expression(expression, in_loop);
                }
            }
            HirStmtKind::FunctionCallStmt { name, args } => {
                self.inline_arguments(args, in_loop);
                if let Some((stmts, _)) = self.inline_call(*name, args, in_loop) {
                    statement.kind = HirStmtKind::InlineBlock { stmts };
                }
            }
            HirStmtKind::If { group, condition, then_branch, else_ifs, else_branch } => {
                self.inline_expression(condition, in_loop);
                self.inline_branch(HirBranch { group: *group, arm: 0 }, then_branch, in_loop);
                for (index, (condition, branch)) in else_ifs.iter_mut().enumerate() {
                    self.inline_expression(condition, in_loop);
                    self.inline_branch(HirBranch { group: *group, arm: index + 1 }, branch, in_loop);
                }
                if let Some(branch) = else_branch {
                    self.inline_branch(HirBranch { group: *group, arm: else_ifs.len() + 1 }, branch, in_loop);
                }
            }
            HirStmtKind::While { condition, body } => {
                self.inline_expression(condition, in_loop);
                self.inline_block(body, true);
            }
            HirStmtKind::For { start, end, step, body, .. } => {
                self.inline_expression(start, in_loop);
                self.inline_expression(end, in_loop);
                if let Some(step) = step {
                    self.inline_expression(step, in_loop);
                }
                self.inline_block(body, true);
            }
            HirStmtKind::InlineBlock { stmts, .. } => self.inline_block(stmts, in_loop),
            _ => {}
        }
    }

    fn inline_arguments(&mut self, arguments: &mut [HirArgument], in_loop: bool) {
        for argument in arguments {
            self.inline_expression(argument.expr_mut(), in_loop);
        }
    }

    fn inline_expression(&mut self, expression: &mut HirExpr, in_loop: bool) {
        match &mut expression.kind {
            HirExprKind::FunctionCall { name, args } => {
                self.inline_arguments(args, in_loop);
                if let Some((stmts, return_type)) = self.inline_call(*name, args, in_loop) {
                    self.added_cost += 1;
                    expression.kind = HirExprKind::InlineBlock { stmts, return_type };
                }
            }
            HirExprKind::InlineBlock { stmts, .. } => self.inline_block(stmts, in_loop),
            HirExprKind::Binary { left, right, .. } => {
                self.inline_expression(left, in_loop);
                self.inline_expression(right, in_loop);
            }
            HirExprKind::Unary { right, .. }
            | HirExprKind::MemberAccess { receiver: right, .. }
            | HirExprKind::RandomChoice { set: right }
            | HirExprKind::As { expr: right, .. }
            | HirExprKind::Yield(right) => self.inline_expression(right, in_loop),
            HirExprKind::ArrayLiteral { elements }
            | HirExprKind::ArrayOrSetLiteral { elements }
            | HirExprKind::TerminalCommand(_, elements)
            | HirExprKind::Tuple(elements) => {
                for element in elements {
                    self.inline_expression(element, in_loop);
                }
            }
            HirExprKind::MethodCall { receiver, method, args, .. } => {
                self.inline_expression(receiver, in_loop);
                if Some(*method) != self.plan.where_method {
                    self.inline_arguments(args, in_loop);
                }
            }
            HirExprKind::Index { receiver, index } => {
                self.inline_expression(receiver, in_loop);
                self.inline_expression(index, in_loop);
            }
            HirExprKind::SetLiteral { elements, range, .. } => {
                for element in elements {
                    self.inline_expression(element, in_loop);
                }
                if let Some(range) = range {
                    self.inline_expression(&mut range.start, in_loop);
                    self.inline_expression(&mut range.end, in_loop);
                    if let Some(step) = &mut range.step {
                        self.inline_expression(step, in_loop);
                    }
                }
            }
            HirExprKind::RandomInt { min, max, step }
            | HirExprKind::RandomFloat { min, max, step } => {
                self.inline_expression(min, in_loop);
                self.inline_expression(max, in_loop);
                if let Some(step) = step {
                    self.inline_expression(step, in_loop);
                }
            }
            HirExprKind::MapLiteral { elements, .. } => {
                for (key, value) in elements {
                    self.inline_expression(key, in_loop);
                    self.inline_expression(value, in_loop);
                }
            }
            HirExprKind::TableLiteral { rows, .. } => {
                for value in rows.iter_mut().flatten() {
                    self.inline_expression(value, in_loop);
                }
            }
            HirExprKind::DatabaseLiteral(elements) => {
                for (_, value) in elements {
                    self.inline_expression(value, in_loop);
                }
            }
            HirExprKind::MailLiteral { fields, .. } => {
                for (_, value) in fields {
                    self.inline_expression(value, in_loop);
                }
            }
            HirExprKind::ModuleCall { args, .. } => self.inline_arguments(args, in_loop),
            HirExprKind::DateFrom { value, format } => {
                self.inline_expression(value, in_loop);
                if let Some(format) = format {
                    self.inline_expression(format, in_loop);
                }
            }
            _ => {}
        }
    }
}
