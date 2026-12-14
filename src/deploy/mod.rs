mod inspect;
mod docker;
mod options;
mod output;
mod plan;
mod runtime;
mod snapshot;

pub use plan::{DeploymentPlan, Preparation};
pub use runtime::{RuntimeImage, RuntimeTrust, TargetPlatform};
pub use snapshot::{ExportEntry, ExportKind, ExportPath};
pub use output::ExportResult;

use crate::frontend::project::ProjectError;
use crate::frontend::source_loader::SourceError;
use crate::error::Span;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeployErrorKind {
    Arguments,
    Unsupported,
    Missing,
    Source,
    Conflict,
    Changed,
    Limit,
    Io,
    Catalog,
}

#[derive(Debug)]
pub struct DeployError {
    kind: DeployErrorKind,
    message: &'static str,
    cause: Option<Box<dyn std::error::Error + Send + Sync>>,
    recovery_path: Option<PathBuf>,
    locations: Vec<(String, Span)>,
    diagnostics_truncated: bool,
}

impl DeployError {
    fn new(kind: DeployErrorKind, message: &'static str) -> Self {
        Self { kind, message, cause: None, recovery_path: None, locations: Vec::new(), diagnostics_truncated: false }
    }

    fn io(cause: std::io::Error) -> Self {
        Self::caused(DeployErrorKind::Io, "Deployment input could not be accessed", cause)
    }

    fn caused(kind: DeployErrorKind, message: &'static str, cause: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self { kind, message, cause: Some(Box::new(cause)), recovery_path: None, locations: Vec::new(), diagnostics_truncated: false }
    }

    fn with_recovery_path(mut self, path: PathBuf) -> Self { self.recovery_path = Some(path); self }

    pub fn kind(&self) -> DeployErrorKind { self.kind }
    pub fn recovery_path(&self) -> Option<&Path> { self.recovery_path.as_deref() }

    fn project(cause: ProjectError, root: Option<&Path>, library: Option<&Path>) -> Self {
        let locations = cause.diagnostics.iter().map(|diagnostic| {
            let path = cause.file_paths.get(diagnostic.span.file);
            let label = if let Some(path) = path.and_then(|path| root.and_then(|root| path.strip_prefix(root).ok())) {
                format!("{path:?}")
            } else if let Some(path) = path.and_then(|path| library.and_then(|library| path.strip_prefix(library).ok())) {
                format!("[library] {path:?}")
            } else { format!("source #{}", diagnostic.span.file) };
            (label, diagnostic.span)
        }).collect();
        let truncated = cause.truncated;
        let mut error = Self::from(cause);
        error.locations = locations;
        error.diagnostics_truncated = truncated;
        error
    }

    pub fn diagnostic(&self) -> String {
        use std::fmt::Write;
        let category = match self.kind {
            DeployErrorKind::Arguments => "arguments",
            DeployErrorKind::Unsupported => "unsupported",
            DeployErrorKind::Missing => "missing",
            DeployErrorKind::Source => "source",
            DeployErrorKind::Conflict => "conflict",
            DeployErrorKind::Changed => "changed",
            DeployErrorKind::Limit => "limit",
            DeployErrorKind::Io => "io",
            DeployErrorKind::Catalog => "catalog",
        };
        let mut text = format!("[deploy:{category}] {self}");
        let source = self.cause.as_deref().and_then(|cause| cause.downcast_ref::<SourceError>())
            .or_else(|| self.cause.as_deref().and_then(|cause| cause.downcast_ref::<ProjectError>())
                .and_then(|project| project.source_error.as_ref()));
        if let Some(source) = source { let _ = write!(text, "\n{source}"); }
        for (path, span) in &self.locations {
            let _ = write!(text, "\n{path}:{}:{}: Source validation failed", span.line, span.col);
        }
        if self.diagnostics_truncated { text.push_str("\nAdditional diagnostics were omitted by the source inspection limit"); }
        text
    }

    pub fn exit_code(&self) -> i32 {
        match self.kind {
            DeployErrorKind::Arguments | DeployErrorKind::Unsupported | DeployErrorKind::Limit => 2,
            DeployErrorKind::Missing => 6,
            DeployErrorKind::Source => 5,
            DeployErrorKind::Conflict | DeployErrorKind::Changed => 4,
            DeployErrorKind::Io | DeployErrorKind::Catalog => 1,
        }
    }
}

impl fmt::Display for DeployError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)?;
        if let Some(path) = &self.recovery_path { write!(f, ": {path:?}")?; }
        Ok(())
    }
}

impl std::error::Error for DeployError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause.as_ref().map(|cause| &**cause as _)
    }
}

impl From<SourceError> for DeployError {
    fn from(cause: SourceError) -> Self {
        use crate::frontend::source_loader::SourceErrorKind;
        let kind = match cause.kind {
            SourceErrorKind::Missing => DeployErrorKind::Missing,
            SourceErrorKind::Changed => DeployErrorKind::Changed,
            SourceErrorKind::Limit => DeployErrorKind::Limit,
            SourceErrorKind::Io => DeployErrorKind::Io,
            _ => DeployErrorKind::Source,
        };
        Self::caused(kind, "Deployment input admission failed", cause)
    }
}

impl From<ProjectError> for DeployError {
    fn from(cause: ProjectError) -> Self {
        let kind = cause.source_error.as_ref().map(|source| match source.kind {
            crate::frontend::source_loader::SourceErrorKind::Missing => DeployErrorKind::Missing,
            crate::frontend::source_loader::SourceErrorKind::Changed => DeployErrorKind::Changed,
            crate::frontend::source_loader::SourceErrorKind::Limit => DeployErrorKind::Limit,
            crate::frontend::source_loader::SourceErrorKind::Io => DeployErrorKind::Io,
            _ => DeployErrorKind::Source,
        }).unwrap_or(DeployErrorKind::Source);
        Self::caused(kind, "Deployment source validation failed", cause)
    }
}

pub fn prepare(args: &[OsString], invocation_dir: &Path, library_root: Option<&Path>) -> Result<Preparation, DeployError> {
    match options::Options::parse(args)? {
        options::ParsedOptions::Help => Ok(Preparation::Help(options::HELP)),
        options::ParsedOptions::Generate(options) => {
            plan::build(options, invocation_dir, library_root).map(Preparation::Planned)
        }
    }
}

pub fn export(plan: &DeploymentPlan) -> Result<ExportResult, DeployError> {
    plan.verify_inputs()?;
    let rendered = docker::render(plan)?;
    output::export(plan, &rendered)
}

pub fn run(args: &[OsString]) -> Result<String, DeployError> {
    let options = match options::Options::parse(args)? {
        options::ParsedOptions::Help => return Ok(options::HELP.to_string()),
        options::ParsedOptions::Generate(options) => options,
    };
    let directory = std::env::current_dir().map_err(DeployError::io)?;
    let library = crate::frontend::source_loader::find_install_lib();
    let plan = plan::build(options, &directory, library.as_deref())?;
    let result = export(&plan)?;
    Ok(command_report(&plan, result))
}

fn command_report(plan: &DeploymentPlan, result: ExportResult) -> String {
    use std::fmt::Write;
    let status = match result {
        ExportResult::DryRun => "Deployment dry-run passed; no files were written",
        ExportResult::Written => "Deployment bundle created",
        ExportResult::Identical => "Deployment bundle is identical; no files were written",
    };
    let trust = match plan.runtime().trust() {
        RuntimeTrust::QualifiedCatalog => "qualified catalog",
        RuntimeTrust::OperatorSupplied => "operator supplied; publisher, architecture and runtime contract require independent verification",
    };
    let mut text = format!("{status}\n\nApplication: {}\nEntry: {:?}\nBundle: {:?}\nPlatform: {}\nRuntime: {}\nTrust: {trust}\n",
        plan.name(), plan.entry().as_str(), plan.output().host_path(plan.root()), plan.runtime().platform(), plan.runtime().reference());
    let host = plan.listener_host().map(|host| format!("{host:?}")).unwrap_or_else(|| "dynamic".to_string());
    let _ = writeln!(text, "Listener: {host}:{}\nPublishing: {}:{} -> {}\nBudgets: memory={} bytes, cpu={} millicpus, pids={}\nRestart: {}",
        plan.container_port(), plan.publish_host(), plan.publish_port(), plan.container_port(),
        plan.memory_bytes(), plan.cpu_millis(), plan.pids_limit(), plan.restart_policy());
    if plan.requires_host_verification() || plan.requires_port_verification() {
        text.push_str("Listener values require runtime verification; declarations do not change application code\n");
    }
    for name in plan.environment_names() { let _ = writeln!(text, "Required environment: {name} (an explicitly empty value is allowed)"); }
    for (name, path) in plan.data_directories() { let _ = writeln!(text, "Persistent data: {name} -> {:?}", path.as_str()); }
    let files = plan.entries().iter().filter(|entry| entry.kind() == ExportKind::File).count();
    let _ = writeln!(text, "Selected input files: {files}");
    text.push_str("\nReview deployment.json and the generated files. From the bundle directory, supply\nthe declared environment and run:\n  docker compose config --quiet\n  docker compose up -d --build\n  docker compose logs -f app\n  docker compose stop\n\nGeneration has not built an image or started an application.\n");
    text
}
