use crate::frontend::ast::{Expr, ExprKind, HaltLevel, MatchArm, MatchPattern, Stmt, StmtKind};

#[derive(Clone, Copy, Default)]
struct Flow {
    falls_through: bool,
    breaks_loop: bool,
}

impl Flow {
    const NEXT: Self = Self { falls_through: true, breaks_loop: false };

    fn merge(&mut self, branch: Self) {
        self.falls_through |= branch.falls_through;
        self.breaks_loop |= branch.breaks_loop;
    }
}

pub(super) fn can_reach_body_end(body: &[Stmt]) -> bool {
    block_flow(body).falls_through
}

fn block_flow(body: &[Stmt]) -> Flow {
    let mut flow = Flow::NEXT;
    for statement in body {
        if !flow.falls_through {
            break;
        }
        let next = statement_flow(&statement.kind);
        flow.falls_through = next.falls_through;
        flow.breaks_loop |= next.breaks_loop;
    }
    flow
}

fn statement_flow(statement: &StmtKind) -> Flow {
    match statement {
        StmtKind::Return(_) | StmtKind::Continue
        | StmtKind::Halt { level: HaltLevel::Error | HaltLevel::Fatal, .. } => Flow::default(),
        StmtKind::Break => Flow { falls_through: false, breaks_loop: true },
        StmtKind::If { condition, then_branch, else_ifs, else_branch } => {
            let branches = std::iter::once((condition.as_ref(), then_branch.as_slice()))
                .chain(else_ifs.iter().map(|(condition, body)| (condition.as_ref(), body.as_slice())));
            conditional_flow(branches, else_branch.as_deref())
        }
        StmtKind::Match { arms, else_arm, .. } => match_flow(arms, else_arm.as_deref()),
        StmtKind::While { condition, body } if bool_literal(condition) == Some(true) => {
            Flow { falls_through: block_flow(body).breaks_loop, breaks_loop: false }
        }
        StmtKind::MultiVarDecl(body) => block_flow(body),
        _ => Flow::NEXT,
    }
}

fn conditional_flow<'a>(
    branches: impl Iterator<Item = (&'a Expr, &'a [Stmt])>,
    else_branch: Option<&[Stmt]>,
) -> Flow {
    let mut flow = Flow::default();
    for (condition, body) in branches {
        let literal = bool_literal(condition);
        if literal != Some(false) {
            flow.merge(block_flow(body));
        }
        if literal == Some(true) {
            return flow;
        }
    }
    flow.merge(else_branch.map_or(Flow::NEXT, block_flow));
    flow
}

fn match_flow(arms: &[MatchArm], else_branch: Option<&[Stmt]>) -> Flow {
    let mut flow = Flow::default();
    for arm in arms {
        let guard = arm.guard.as_deref().map_or(Some(true), bool_literal);
        if guard != Some(false) {
            flow.merge(block_flow(&arm.body));
        }
        if matches!(arm.pattern, MatchPattern::Alias(_)) && guard == Some(true) {
            return flow;
        }
    }
    flow.merge(else_branch.map_or(Flow::NEXT, block_flow));
    flow
}

fn bool_literal(expression: &Expr) -> Option<bool> {
    match expression.kind {
        ExprKind::BoolLiteral(value) => Some(value),
        _ => None,
    }
}
