use super::{DeployError, DeployErrorKind};
use crate::frontend::ast::{ExprKind, Stmt, StmtKind};
use crate::frontend::project::{CheckedProject, inspect_project};
use crate::frontend::source_loader::SourceLoader;
use std::net::IpAddr;
use std::path::Path;

pub(crate) struct Inspection {
    pub project: CheckedProject,
    pub port: u16,
    pub host: Option<String>,
    pub dynamic_port: bool,
    pub verify_host: bool,
}

fn nested_server(statements: &[Stmt]) -> bool {
    statements.iter().any(|statement| match &statement.kind {
        StmtKind::Serve { .. } => true,
        StmtKind::FunctionDef { body, .. } | StmtKind::While { body, .. }
        | StmtKind::For { body, .. } | StmtKind::MultiVarDecl(body) => nested_server(body),
        StmtKind::FiberDef { body, halt_arms, .. } => {
            nested_server(body) || halt_arms.iter().any(|arm| nested_server(&arm.body))
        }
        StmtKind::If { then_branch, else_ifs, else_branch, .. } => {
            nested_server(then_branch) || else_ifs.iter().any(|(_, body)| nested_server(body))
                || else_branch.as_ref().is_some_and(|body| nested_server(body))
        }
        StmtKind::Match { arms, else_arm, .. } => {
            arms.iter().any(|arm| nested_server(&arm.body))
                || else_arm.as_ref().is_some_and(|body| nested_server(body))
        }
        _ => false,
    })
}

pub(crate) fn inspect(entry: &Path, loader: SourceLoader, declared_port: Option<u16>) -> Result<Inspection, DeployError> {
    let root = loader.project_root().map(Path::to_path_buf);
    let library = loader.library_root().map(Path::to_path_buf);
    let project = inspect_project(entry, loader)
        .map_err(|cause| DeployError::project(cause, root.as_deref(), library.as_deref()))?;
    let statements = &project.program.stmts;
    let Some((terminal, preceding)) = statements.split_last() else {
        return Err(DeployError::new(DeployErrorKind::Unsupported, "Deployment requires one terminal top-level HTTP server"));
    };
    let StmtKind::Serve { port, host, .. } = &terminal.kind else {
        return Err(DeployError::new(DeployErrorKind::Unsupported, "Deployment requires one terminal top-level HTTP server"));
    };
    if nested_server(preceding) {
        return Err(DeployError::new(DeployErrorKind::Unsupported, "Multiple, conditional or nested HTTP servers are outside this deployment profile"));
    }
    let (port, dynamic_port) = match port.kind {
        ExprKind::IntLiteral(value) => {
            let port = u16::try_from(value).ok().filter(|port| *port != 0)
                .ok_or_else(|| DeployError::new(DeployErrorKind::Source, "Literal HTTP port is outside 1..65535"))?;
            if declared_port.is_some_and(|declared| declared != port) {
                return Err(DeployError::new(DeployErrorKind::Arguments, "Declared container port differs from the literal application port"));
            }
            (port, false)
        }
        _ => (declared_port.ok_or_else(|| DeployError::new(DeployErrorKind::Arguments, "A dynamic listening port requires --container-port; this declaration does not change application code"))?, true),
    };
    let host = match host {
        None => Some("127.0.0.1".to_string()),
        Some(expression) => match expression.kind {
            ExprKind::StringLiteral(value) => Some(project.interner.lookup(value).to_string()),
            _ => None,
        },
    };
    let address = host.as_deref().and_then(|host| host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>().ok());
    if address.is_some_and(|address| address.is_loopback())
        || host.as_deref().is_some_and(|host| host.eq_ignore_ascii_case("localhost"))
    {
        return Err(DeployError::new(DeployErrorKind::Source, "Application listens on container loopback; choose an application listener reachable from the container network"));
    }
    let verify_host = address.is_none();
    Ok(Inspection { project, port, host, dynamic_port, verify_host })
}
