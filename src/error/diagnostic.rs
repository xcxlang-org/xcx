use crate::error::span::Span;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    pub severity: Severity,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

#[derive(Clone, Debug)]
pub struct DiagnosticCollector {
    state: std::sync::Arc<parking_lot::Mutex<CollectedDiagnostics>>,
    max_count: usize,
    max_bytes: usize,
}

#[derive(Debug, Default)]
struct CollectedDiagnostics {
    diagnostics: Vec<Diagnostic>,
    bytes: usize,
    truncated: bool,
}

impl DiagnosticCollector {
    pub fn new(max_count: usize, max_bytes: usize) -> Self {
        Self {
            state: std::sync::Arc::new(parking_lot::Mutex::new(CollectedDiagnostics::default())),
            max_count,
            max_bytes,
        }
    }

    pub fn emit(&self, message: &'static str, span: Span) {
        self.emit_with_hint(message, span, None);
    }

    pub fn emit_with_hint(&self, message: &'static str, span: Span, hint: Option<&'static str>) {
        let mut state = self.state.lock();
        let extra = hint.map_or(0, str::len);
        if state.diagnostics.len() >= self.max_count
            || message.len() + extra > self.max_bytes.saturating_sub(state.bytes)
        {
            state.truncated = true;
            return;
        }
        state.bytes += message.len() + extra;
        state.diagnostics.push(Diagnostic {
            message: message.to_string(),
            span,
            severity: Severity::Error,
            hint: hint.map(str::to_string),
        });
    }

    pub fn is_truncated(&self) -> bool { self.state.lock().truncated }

    pub fn snapshot(&self) -> Vec<Diagnostic> { self.state.lock().diagnostics.clone() }
}
