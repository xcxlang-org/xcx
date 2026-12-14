use crate::error::{Diagnostic, DiagnosticCollector, Span};
use crate::frontend::ast::Program;
use crate::frontend::lexer::Lexer;
use crate::frontend::parser::{Parser, expander::Expander};
use crate::frontend::source_loader::{IncludeEdge, SourceError, SourceErrorKind, SourceFile, SourceLoader, SourceOrigin};
use crate::intern::Interner;
use crate::sema::{Checker, SymbolTable};
use std::fmt;
use std::path::{Path, PathBuf};

pub struct CheckedProject {
    pub program: Program,
    pub interner: Interner,
    pub sources: Vec<SourceFile>,
    pub includes: Vec<IncludeEdge>,
    pub file_paths: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct ProjectError {
    pub diagnostics: Vec<Diagnostic>,
    pub file_paths: Vec<PathBuf>,
    pub truncated: bool,
    pub source_error: Option<SourceError>,
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Project source validation failed")
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source_error.as_ref().map(|error| error as _)
    }
}

pub fn inspect_project(entry: &Path, mut loader: SourceLoader) -> Result<CheckedProject, ProjectError> {
    let limits = loader.limits().ok_or_else(|| ProjectError {
        diagnostics: Vec::new(), file_paths: Vec::new(), truncated: false,
        source_error: Some(SourceError::new(SourceErrorKind::OutsideRoot, entry)),
    })?;
    let diagnostics = DiagnosticCollector::new(limits.diagnostics, limits.diagnostic_bytes);
    let mut file_paths = Vec::new();
    let error = |source_error, paths: Vec<PathBuf>| ProjectError {
        diagnostics: diagnostics.snapshot(), file_paths: paths,
        truncated: diagnostics.is_truncated(), source_error,
    };
    let entry_path = if entry.is_absolute() { entry.to_path_buf() } else {
        loader.project_root().ok_or_else(|| error(None, Vec::new()))?.join(entry)
    };
    let approved = loader.probe(&entry_path).map_err(|cause| error(Some(cause), Vec::new()))?
        .ok_or_else(|| error(Some(SourceError::new(SourceErrorKind::Missing, &entry_path)), Vec::new()))?;
    if approved.origin() != SourceOrigin::Project {
        return Err(error(Some(SourceError::new(SourceErrorKind::OutsideRoot, &entry_path)), Vec::new()));
    }
    let entry = loader.read_source(approved).map_err(|cause| error(Some(cause), Vec::new()))?;
    file_paths.push(entry.path.clone());
    loader.charge_parse(&entry).map_err(|cause| error(Some(cause), file_paths.clone()))?;
    let lexer = Lexer::new_in_file(&entry.text, 0);
    let mut parser = Parser::new_collecting(&entry.text, lexer, Interner::new(), diagnostics.clone());
    let program = parser.parse_program();
    if parser.has_error { return Err(error(None, file_paths)); }
    let mut interner = parser.into_interner();
    let project_lib = loader.project_root().map(|root| root.join("lib"));
    let library = loader.library_root().map(Path::to_path_buf);
    let mut expander = Expander::collecting(&mut interner, loader, &entry, diagnostics.clone());
    if let Some(path) = &project_lib { expander.add_include_path(path.clone()); }
    if let Some(path) = library {
        if project_lib.as_ref() != Some(&path) { expander.add_include_path(path); }
    }
    let mut program = match expander.expand(program, entry.path.parent().unwrap_or(Path::new("."))) {
        Ok(program) => program,
        Err(_) => {
            if diagnostics.snapshot().is_empty() {
                diagnostics.emit("Source include validation failed", expander.failure_span);
            }
            return Err(error(expander.source_error.take(), expander.file_paths.clone()));
        }
    };
    file_paths = expander.file_paths.clone();
    loader = expander.into_source_loader();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    for failure in checker.check(&mut program, &mut symbols) {
        diagnostics.emit("Source type validation failed", failure.span);
    }
    if !diagnostics.snapshot().is_empty() || diagnostics.is_truncated() {
        return Err(error(None, file_paths));
    }
    loader.verify_sources().map_err(|cause| {
        diagnostics.emit("Source input changed during inspection", Span::default());
        error(Some(cause), file_paths.clone())
    })?;
    let (sources, includes) = loader.into_inventory();
    Ok(CheckedProject { program, interner, sources, includes, file_paths })
}
