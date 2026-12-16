use crate::frontend::ast::{Program, Stmt, StmtKind, Expr, ExprKind, MatchArm, MatchPattern};
use crate::frontend::ast::visit_mut::{VisitorMut, walk_expr, walk_match_arm, walk_stmt};
use crate::intern::{Interner, StringId};
use crate::frontend::lexer::Lexer;
use crate::frontend::parser::Parser;
use crate::frontend::source_loader::{ApprovedSource, IncludeEdge, SourceError, SourceFile, SourceLoader};
use crate::error::{DiagnosticCollector, Span};
use std::path::{Path, PathBuf};
use std::collections::{HashSet, HashMap};

pub struct Expander<'a> {
    interner: &'a mut Interner,
    visiting_files: HashSet<PathBuf>,
    included_files: HashSet<PathBuf>,
    aliases: HashMap<StringId, String>,
    alias_exports: Vec<(StringId, HashSet<StringId>)>,
    include_paths: Vec<PathBuf>,
    next_file_id: usize,
    pub file_sources: Vec<(String, String)>,
    pub file_paths: Vec<PathBuf>,
    pub(crate) source_error: Option<SourceError>,
    pub(crate) failure_span: Span,
    loader: SourceLoader,
    diagnostics: Option<DiagnosticCollector>,
    source_stack: Vec<usize>,
}

impl<'a> Expander<'a> {
    pub fn new(interner: &'a mut Interner) -> Self {
        Self {
            interner,
            visiting_files: HashSet::new(),
            included_files: HashSet::new(),
            aliases: HashMap::new(),
            alias_exports: Vec::new(),
            include_paths: Vec::new(),
            next_file_id: 1,
            file_sources: Vec::new(),
            file_paths: vec![PathBuf::new()],
            source_error: None,
            failure_span: Span::default(),
            loader: SourceLoader::unrestricted(),
            diagnostics: None,
            source_stack: Vec::new(),
        }
    }

    pub(crate) fn collecting(interner: &'a mut Interner, loader: SourceLoader, entry: &SourceFile, diagnostics: DiagnosticCollector) -> Self {
        let mut expander = Self::new(interner);
        expander.visiting_files.insert(entry.path.clone());
        expander.file_paths[0] = entry.path.clone();
        expander.source_stack.push(entry.id);
        expander.loader = loader;
        expander.diagnostics = Some(diagnostics);
        expander
    }

    pub(crate) fn into_source_loader(self) -> SourceLoader { self.loader }

    fn probe_candidate(&mut self, path: &Path) -> Result<Option<ApprovedSource>, String> {
        self.loader.probe(path).map_err(|error| {
            let message = error.to_string();
            self.source_error = Some(error);
            message
        })
    }

    pub fn add_include_path(&mut self, path: PathBuf) {
        self.include_paths.push(path);
    }

    pub fn expand(&mut self, program: Program, current_dir: &Path) -> Result<Program, String> {
        let mut stmts = Vec::new();
        for stmt in program.stmts {
            match stmt.kind {
                StmtKind::Include { path, alias } => {
                    self.failure_span = stmt.span;
                    let path_str = self.interner.lookup(path).to_string();
                    self.loader.begin_include(self.source_stack.len(), Path::new(&path_str)).map_err(|error| {
                        let message = error.to_string();
                        self.source_error = Some(error);
                        message
                    })?;
                    
                    let mut resolved_path = None;
                    
                    let full_path = current_dir.join(&path_str);
                    for cand in include_candidates(&path_str, current_dir, &self.include_paths) {
                        if let Some(approved) = self.probe_candidate(&cand)? {
                            resolved_path = Some(approved);
                            break;
                        }
                    }
                    
                    let approved = resolved_path.ok_or_else(|| {
                        if self.loader.is_scoped() {
                            self.source_error = Some(SourceError::new(
                                crate::frontend::source_loader::SourceErrorKind::Missing, &full_path,
                            ));
                        }
                        format!("File not found: {} (tried: {} and library paths)", path_str, full_path.display())
                    })?;
                    let canonical_path = approved.path.clone();

                    if self.visiting_files.contains(&canonical_path) {
                        return Err(format!("Circular dependency detected: {}", path_str));
                    }

                    if alias.is_none() && self.included_files.contains(&canonical_path) && !self.loader.is_scoped() {
                        continue;
                    }

                    let loaded = self.loader.read_source(approved).map_err(|error| {
                        self.source_error = Some(error);
                        format!("Could not read file: {}", path_str)
                    })?;
                    if let Some(&from) = self.source_stack.last() {
                        self.loader.record_include(IncludeEdge {
                            from, to: loaded.id, spelling: path_str.clone(),
                            resolved_path: loaded.path.clone(), origin: loaded.origin, span: stmt.span,
                        });
                    }
                    if alias.is_none() && self.included_files.contains(&canonical_path) {
                        continue;
                    }

                    if alias.is_none() {
                        self.included_files.insert(canonical_path.clone());
                    }

                    self.visiting_files.insert(canonical_path.clone());

                    self.loader.charge_parse(&loaded).map_err(|error| {
                        let message = error.to_string();
                        self.source_error = Some(error);
                        message
                    })?;
                    let source = loaded.text;
                    let file_id = self.next_file_id;
                    self.next_file_id += 1;
                    self.file_paths.push(canonical_path.clone());
                    if self.diagnostics.is_none() {
                        self.file_sources.push((path_str.clone(), source.to_string()));
                    }
                    let lexer = Lexer::new_in_file(&source, file_id);
                    let mut parser = if let Some(diagnostics) = &self.diagnostics {
                        Parser::new_collecting(&source, lexer, (*self.interner).clone(), diagnostics.clone())
                    } else {
                        Parser::new_with_interner(&source, lexer, (*self.interner).clone())
                    };
                    let sub_program = parser.parse_program();
                    let has_error = parser.has_error;
                    *self.interner = parser.into_interner();
                    if has_error {
                        return Err(format!("Included source validation failed: {path_str}"));
                    }

                    self.source_stack.push(loaded.id);

                    let new_current_dir = canonical_path.parent().unwrap_or(Path::new("."));
                    
                    if let Some(alias_id) = alias {
                        let alias_str = self.interner.lookup(alias_id).to_string();
                        self.aliases.insert(alias_id, alias_str.clone());
                        let mut expanded_sub = self.expand(sub_program, new_current_dir)?;
                        self.alias_exports.push((alias_id, collect_top_level_names(&expanded_sub)));
                        self.prefix_program(&mut expanded_sub, &alias_str);
                        stmts.extend(expanded_sub.stmts);
                    } else {
                        let expanded_sub = self.expand(sub_program, new_current_dir)?;
                        stmts.extend(expanded_sub.stmts);
                    }

                    self.source_stack.pop();

                    self.visiting_files.remove(&canonical_path);
                }
                _ => {
                    let mut stmt = stmt;
                    self.visit_stmt(&mut stmt);
                    stmts.push(stmt);
                }
            }
        }
        Ok(Program { stmts })
    }

    fn prefix_program(&mut self, program: &mut Program, prefix: &str) {
        let mut qualifier = ModuleQualifier {
            interner: self.interner,
            prefix,
            names: collect_top_level_names(program),
        };
        for stmt in &mut program.stmts {
            qualifier.visit_stmt(stmt);
        }
    }
}

impl VisitorMut for Expander<'_> {
    fn visit_expr(&mut self, expr: &mut Expr) {
        walk_expr(self, expr);
        match &mut expr.kind {
            ExprKind::MethodCall { receiver, method, args, .. } => {
                if let ExprKind::Identifier(id) = receiver.kind
                    && let Some(prefix) = self.aliases.get(&id)
                {
                    let member = self.interner.lookup(*method);
                    let name = self.interner.intern(&format!("{prefix}.{member}"));
                    expr.kind = ExprKind::FunctionCall { name, args: std::mem::take(args) };
                }
            }
            ExprKind::Identifier(id) => {
                let name = self.interner.lookup(*id);
                if is_math_constant_name(name)
                    && let Some((alias, _)) = self.alias_exports.iter().find(|(_, names)| names.contains(id))
                {
                    let prefix = &self.aliases[alias];
                    *id = self.interner.intern(&format!("{prefix}.{name}"));
                }
            }
            ExprKind::MemberAccess { receiver, member } => {
                if let ExprKind::Identifier(id) = receiver.kind {
                    let name = self.interner.lookup(id);
                    let belongs_to_alias = self.aliases.contains_key(&id) || self.aliases.values().any(|prefix| {
                        name.strip_prefix(prefix).is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('.'))
                    });
                    if belongs_to_alias || name == "math" {
                        let member = self.interner.lookup(*member);
                        expr.kind = ExprKind::Identifier(self.interner.intern(&format!("{name}.{member}")));
                    }
                }
            }
            _ => {}
        }
    }
}

struct ModuleQualifier<'a> {
    interner: &'a mut Interner,
    prefix: &'a str,
    names: HashSet<StringId>,
}

impl ModuleQualifier<'_> {
    fn qualify(&mut self, id: &mut StringId) {
        if !self.names.contains(id) {
            return;
        }
        let name = self.interner.lookup(*id);
        if matches!(name,
            "json" | "date" | "store" | "halt" | "terminal" | "net" | "env" | "crypto" | "EMPTY"
            | "math" | "random" | "i" | "f" | "s" | "b" | "from" | "main"
        ) || name.strip_prefix(self.prefix).is_some_and(|suffix| suffix.starts_with('.')) {
            return;
        }
        *id = self.interner.intern(&format!("{}.{name}", self.prefix));
    }
}

impl VisitorMut for ModuleQualifier<'_> {
    fn visit_stmt(&mut self, stmt: &mut Stmt) {
        match &mut stmt.kind {
            StmtKind::VarDecl { name, .. } | StmtKind::Assign { name, .. } | StmtKind::Input(name, _)
            | StmtKind::FunctionDef { name, .. } | StmtKind::FiberDef { name, .. }
            | StmtKind::FunctionCallStmt { name, .. } | StmtKind::FiberDecl { fiber_name: name, .. }
            | StmtKind::For { var_name: name, .. } | StmtKind::JsonInject { table: name, .. }
            | StmtKind::NetRequestStmt { target: name, .. } => self.qualify(name),
            _ => {}
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &mut Expr) {
        match &mut expr.kind {
            ExprKind::Identifier(name) | ExprKind::FunctionCall { name, .. } => self.qualify(name),
            _ => {}
        }
        walk_expr(self, expr);
    }

    fn visit_match_arm(&mut self, arm: &mut MatchArm) {
        let hidden = match arm.pattern {
            MatchPattern::Alias(name) if self.names.remove(&name) => Some(name),
            _ => None,
        };
        walk_match_arm(self, arm);
        if let Some(name) = hidden {
            self.names.insert(name);
        }
    }
}

pub(crate) fn include_candidates(spelling: &str, current_dir: &Path, include_paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut candidates = vec![current_dir.join(spelling)];
    let redirects = [
        ("math.xcx", "mathlib/src/math.xcx"),
        ("pax.xcx", "pax/src/pax.xcx"),
        ("doc.xcx", "explainer/explainer.xcx"),
        ("explainer.xcx", "explainer/explainer.xcx"),
    ];
    for (name, destination) in redirects {
        if spelling == name || spelling.ends_with(&format!("/{name}")) || spelling.ends_with(&format!("\\{name}")) {
            candidates.push(current_dir.join(spelling.replace(name, destination)));
        }
    }
    if !Path::new(spelling).is_absolute() {
        for root in include_paths {
            candidates.push(root.join(spelling));
            for (name, destination) in redirects {
                if spelling == name { candidates.push(root.join(destination)); }
            }
        }
    }
    candidates
}

fn collect_top_level_names(program: &Program) -> HashSet<StringId> {
    let mut names = HashSet::new();
    for stmt in &program.stmts {
        match &stmt.kind {
            StmtKind::VarDecl { name, .. }
            | StmtKind::FunctionDef { name, .. }
            | StmtKind::FiberDef { name, .. } => { names.insert(*name); }
            _ => {}
        }
    }
    names
}

fn is_math_constant_name(name: &str) -> bool {
    matches!(
        name,
        "PI" | "E" | "TAU" | "PHI" | "SQRT2" | "LN2" | "LN10" | "INF" | "INT_MAX" | "INT_MIN"
    )
}
