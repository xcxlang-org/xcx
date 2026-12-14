use crate::error::diagnostic::{Diagnostic, Severity};
use crate::error::hint::print_hint;

pub struct Reporter<'a> {
    files: Vec<(String, Vec<&'a str>)>,
    diagnostics: Vec<Diagnostic>,
}

const ANSI_RED: &str = "\x1b[31;1m";
const ANSI_YELLOW: &str = "\x1b[33;1m";
const ANSI_CYAN: &str = "\x1b[36m";
const ANSI_BOLD: &str = "\x1b[1m";
const ANSI_RESET: &str = "\x1b[0m";

impl<'a> Reporter<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            files: vec![(String::new(), source.lines().collect())],
            diagnostics: Vec::new(),
        }
    }

    pub fn with_files(files: &'a [(String, String)]) -> Self {
        Self {
            files: files
                .iter()
                .map(|(path, src)| (path.clone(), src.lines().collect()))
                .collect(),
            diagnostics: Vec::new(),
        }
    }

    pub fn emit(&mut self, diagnostic: Diagnostic) {
        self.print_diagnostic(&diagnostic);
        self.diagnostics.push(diagnostic);
    }

    fn print_diagnostic(&self, d: &Diagnostic) {
        let level_color = match d.severity {
            Severity::Error => ANSI_RED,
            Severity::Warning => ANSI_YELLOW,
            Severity::Note => ANSI_CYAN,
        };

        let level_str = match d.severity {
            Severity::Error => "ERROR",
            Severity::Warning => "WARNING",
            Severity::Note => "NOTE",
        };

        println!("{}{}{}: {}{}{}", level_color, ANSI_BOLD, level_str, ANSI_RESET, ANSI_BOLD, d.message);

        let file_idx = if d.span.file < self.files.len() { d.span.file } else { 0 };
        let (path, lines) = &self.files[file_idx];
        let line = d.span.line;
        let col = d.span.col;
        let len = d.span.len;

        if line > 0 && line <= lines.len() {
            if file_idx != 0 {
                println!("{}--> {}:{}:{}{}", ANSI_CYAN, path, line, col, ANSI_RESET);
            }
            let line_content = lines[line - 1];
            println!("{} {:>3} |{} {}", ANSI_CYAN, line, ANSI_RESET, line_content);

            let padding = " ".repeat(col + 6);
            let highlight = if len > 0 { "~".repeat(len) } else { "^".to_string() };
            println!("{}{}{}{}", padding, ANSI_YELLOW, highlight, ANSI_RESET);
        }
        if let Some(hint) = &d.hint {
            print_hint(hint);
        }
        println!();
    }

    pub fn error(&mut self, line: usize, col: usize, len: usize, message: &str) {
        self.error_with_hint(line, col, len, message, None);
    }

    pub fn error_with_hint(&mut self, line: usize, col: usize, len: usize, message: &str, hint: Option<&str>) {
        use crate::error::span::Span;
        self.emit(Diagnostic {
            message: message.to_string(),
            span: Span { file: 0, line, col, len },
            severity: Severity::Error,
            hint: hint.map(str::to_string),
        });
    }
}
