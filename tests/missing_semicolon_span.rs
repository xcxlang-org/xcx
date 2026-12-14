use std::process::Command;
use xcx::error::{Diagnostic, DiagnosticCollector, Reporter, Severity, Span};
use xcx::frontend::lexer::Lexer;
use xcx::frontend::parser::Parser;
use xcx::intern::Interner;

const BRACE_HINT: &str = "This '}' closes an expression, not a code block, so it needs ';'.";

fn run_check(name: &str, source: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_missing_semi_{}_{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{}.xcx", name));
    std::fs::write(&file, source).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg("--check")
        .arg(&file)
        .output()
        .expect("failed to spawn xcx");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn collect_diagnostics(source: &str, file_id: usize) -> Vec<Diagnostic> {
    let diagnostics = DiagnosticCollector::new(16, 4096);
    let lexer = Lexer::new_in_file(source, file_id);
    let mut parser = Parser::new_collecting(source, lexer, Interner::new(), diagnostics.clone());
    parser.parse_program();
    assert!(parser.has_error);
    diagnostics.snapshot()
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[test]
fn missing_semicolon_points_after_last_token_before_next_line() {
    let src = "i: x = 1\n>! x;\n";
    let (code, stdout, stderr) = run_check("next_line", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains("Expected ';' at the end of the statement.\n   1 | i: x = 1\n               ~"),
        "expected marker right after '1' on line 1, got:\n{clean}"
    );
    assert!(!clean.contains("   2 |"), "must not report on line 2:\n{clean}");
    assert!(!clean.contains("HINT:"), "must not print hint for non-brace expression:\n{clean}");

    let diags = collect_diagnostics(src, 0);
    assert_eq!(diags[0].span.line, 1);
    assert_eq!(diags[0].span.col, 9);
    assert_eq!(diags[0].span.len, 1);
    assert_eq!(diags[0].hint, None);
}

#[test]
fn missing_semicolon_after_assigned_mail_send_emits_brace_hint() {
    let src = concat!(
        "mail: out {\n",
        "    host = \"127.0.0.1\",\n",
        "    port = 2525,\n",
        "    from = \"a@example.com\",\n",
        "    allow = [\"example.com\"],\n",
        "    dry_run = true\n",
        "}\n",
        "json: r = out.send {\n",
        "    to = [\"b@example.com\"],\n",
        "    subject = \"Hi\",\n",
        "    text = \"Body\"\n",
        "}\n",
        ">! r.messageId;\n",
    );
    let (code, stdout, stderr) = run_check("mail_send_assign", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains(&format!(
            "Expected ';' at the end of the statement.\n  12 | }}\n        ~\nHINT: {BRACE_HINT}"
        )),
        "expected marker and hint right after '}}' on line 12, got:\n{clean}"
    );
    assert!(!clean.contains("  13 |"), "must not report on line 13:\n{clean}");

    let diags = collect_diagnostics(src, 2);
    assert_eq!(diags[0].span.file, 2);
    assert_eq!(diags[0].span.line, 12);
    assert_eq!(diags[0].span.col, 2);
    assert_eq!(diags[0].hint.as_deref(), Some(BRACE_HINT));
}

#[test]
fn missing_semicolon_after_standalone_mail_send_emits_brace_hint() {
    let src = concat!(
        "mail: out {\n",
        "    host = \"127.0.0.1\",\n",
        "    port = 2525,\n",
        "    from = \"a@example.com\",\n",
        "    allow = [\"example.com\"],\n",
        "    dry_run = true\n",
        "}\n",
        "out.send {\n",
        "    to = [\"b@example.com\"],\n",
        "    subject = \"Hi\",\n",
        "    text = \"Body\"\n",
        "}\n",
        ">! \"next\";\n",
    );
    let (code, stdout, stderr) = run_check("mail_send_stmt", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains(&format!(
            "Expected ';' at the end of the statement.\n  12 | }}\n        ~\nHINT: {BRACE_HINT}"
        )),
        "expected marker and hint right after '}}' on line 12, got:\n{clean}"
    );

    let diags = collect_diagnostics(src, 0);
    assert_eq!(diags[0].span.line, 12);
    assert_eq!(diags[0].span.col, 2);
    assert_eq!(diags[0].hint.as_deref(), Some(BRACE_HINT));
}

#[test]
fn missing_semicolon_after_yield_mail_send_as_emits_brace_hint() {
    let src = concat!(
        "mail: out {\n",
        "    host = \"127.0.0.1\",\n",
        "    port = 2525,\n",
        "    from = \"a@example.com\",\n",
        "    allow = [\"example.com\"],\n",
        "    dry_run = true\n",
        "}\n",
        "fiber f() {\n",
        "    yield out.send {\n",
        "        to = [\"b@example.com\"],\n",
        "        subject = \"Hi\",\n",
        "        text = \"Body\"\n",
        "    } as sent\n",
        "    >! sent;\n",
        "}\n",
    );
    let (code, stdout, stderr) = run_check("yield_mail_send_as", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains(&format!(
            "Expected ';' at the end of the statement.\n  13 |     }} as sent\n                    ~\nHINT: {BRACE_HINT}"
        )),
        "expected marker and hint right after 'sent' on line 13, got:\n{clean}"
    );

    let diags = collect_diagnostics(src, 0);
    assert_eq!(diags[0].span.line, 13);
    assert_eq!(diags[0].span.col, 14);
    assert_eq!(diags[0].hint.as_deref(), Some(BRACE_HINT));
}

#[test]
fn missing_semicolon_after_net_request_as_emits_brace_hint() {
    let src = concat!(
        "net.request {\n",
        "    method = \"GET\",\n",
        "    url = \"http://127.0.0.1:8080/ping\"\n",
        "} as resp\n",
        ">! resp;\n",
    );
    let (code, stdout, stderr) = run_check("net_request_as", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains(&format!(
            "Expected ';' at the end of the statement.\n   4 | }} as resp\n                ~\nHINT: {BRACE_HINT}"
        )),
        "expected marker and hint right after 'resp' on line 4, got:\n{clean}"
    );

    let diags = collect_diagnostics(src, 0);
    assert_eq!(diags[0].span.line, 4);
    assert_eq!(diags[0].span.col, 10);
    assert_eq!(diags[0].hint.as_deref(), Some(BRACE_HINT));
}

#[test]
fn missing_semicolon_points_after_multiline_raw_block_without_brace_hint() {
    let src = "json: j <<<\n{\n    \"a\": 1\n}\n>>>\n>! j;\n";
    let (code, stdout, stderr) = run_check("raw_block", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains("Expected ';' at the end of the statement.\n   5 | >>>\n          ~"),
        "expected marker right after '>>>' on line 5, got:\n{clean}"
    );
    assert!(!clean.contains("   6 |"), "must not report on line 6:\n{clean}");
    assert!(!clean.contains("HINT:"), "raw block does not end with '}}':\n{clean}");

    let diags = collect_diagnostics(src, 0);
    assert_eq!(diags[0].span.line, 5);
    assert_eq!(diags[0].span.col, 4);
    assert_eq!(diags[0].hint, None);
}

#[test]
fn missing_semicolon_at_eof_points_after_last_token() {
    let src = "i: x = 42\n";
    let (code, stdout, stderr) = run_check("eof", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains("Expected ';' at the end of the statement.\n   1 | i: x = 42\n                ~"),
        "expected marker right after '42' on line 1, got:\n{clean}"
    );
    assert!(!clean.contains("HINT:"));
}

#[test]
fn missing_semicolon_same_line_points_after_first_statement() {
    let src = "i: x = 1 >! x;\n";
    let (code, stdout, stderr) = run_check("same_line", src);
    assert_eq!(code, 1, "expected compile failure: {stdout}\n{stderr}");
    let clean = strip_ansi(&stdout);
    assert!(
        clean.contains("Expected ';' at the end of the statement.\n   1 | i: x = 1 >! x;\n               ~"),
        "expected marker right after '1' on line 1, got:\n{clean}"
    );
    assert!(!clean.contains("HINT:"));

    let diags = collect_diagnostics(src, 0);
    assert_eq!(diags[0].span.line, 1);
    assert_eq!(diags[0].span.col, 9);
    assert_eq!(diags[0].hint, None);
}

#[test]
fn block_and_declaration_s112_errors_never_emit_brace_expression_hint() {
    let cases = [
        ("end_semi", "if (true) then\n    >! 1;\nend;\n"),
        ("func_semi", "func f() {\n    >! 1;\n};\n"),
        ("fiber_semi", "fiber f() {\n    >! 1;\n};\n"),
        ("array_semi", "array:i: a {1, 2};\n"),
        ("set_semi", "set:N: s {1, 2};\n"),
        ("map_semi", "map: m {\n    schema = [s <-> i]\n    data = [EMPTY]\n};\n"),
        ("table_semi", "table: t {\n    columns = [id::i]\n    rows = [EMPTY]\n};\n"),
        ("db_semi", "database: d {\n    engine = \"sqlite\",\n    path = \"a.db\"\n};\n"),
        ("mail_semi", "mail: out {\n    host = \"127.0.0.1\",\n    port = 2525,\n    from = \"a@example.com\",\n    allow = [\"example.com\"],\n    dry_run = true\n};\n"),
        ("serve_semi", "fiber h(json: req -> json) {\n    return <<< {} >>>;\n}\nserve: s {\n    port = 8080,\n    routes = [\"*\" :: h]\n};\n"),
    ];
    for (name, src) in cases {
        let (code, stdout, stderr) = run_check(name, src);
        assert_eq!(code, 1, "[{name}] expected S112 failure: {stdout}\n{stderr}");
        let clean = strip_ansi(&stdout);
        assert!(clean.contains("[S112]"), "[{name}] expected S112:\n{clean}");
        assert!(!clean.contains("HINT:"), "[{name}] must not emit brace expression hint:\n{clean}");

        let diags = collect_diagnostics(src, 0);
        assert!(diags.iter().all(|d| d.hint.is_none()), "[{name}] expected no hint in diagnostics");
    }
}

#[test]
fn generic_diagnostic_hint_module_formats_separate_line() {
    let diag = Diagnostic {
        message: "Example error".to_string(),
        span: Span { file: 0, line: 1, col: 1, len: 1 },
        severity: Severity::Error,
        hint: None,
    }
    .with_hint("Custom hint text.");

    let mut reporter = Reporter::new("x");
    reporter.emit(diag.clone());
    assert_eq!(diag.hint.as_deref(), Some("Custom hint text."));
    let formatted = strip_ansi(&xcx::error::hint::format_hint("Custom hint text."));
    assert_eq!(formatted, "HINT: Custom hint text.");
}
