use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};

const FIELDS: &str = "host = \"localhost\", port = 587, from = \"sender@example.com\", allow = [\"example.com\"], dry_run = true";

fn diagnostics(source: &str) -> Vec<String> {
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    assert!(!parser.has_error, "{source}");
    let interner = parser.into_interner();
    Checker::new(&interner).check(&mut program, &mut SymbolTable::new())
        .into_iter().map(|error| error.kind.to_diagnostic_message()).collect()
}

fn require_code(source: &str, code: &str) {
    let messages = diagnostics(source);
    assert!(messages.iter().any(|message| message.contains(&format!("[{code}]"))), "{source}: {messages:?}");
}

#[test]
fn credentials_reject_literals_wrong_methods_wrong_arity_and_invalid_static_names() {
    for (user, pass) in [
        ("\"password\"", "env.get(\"PASS\")"),
        ("env.args()", "env.get(\"PASS\")"),
        ("env.get()", "env.get(\"PASS\")"),
        ("env.get(\"USER\", \"EXTRA\")", "env.get(\"PASS\")"),
        ("env.get(42)", "env.get(\"PASS\")"),
        ("env.get(\"A=B\")", "env.get(\"PASS\")"),
        ("env.get(\"USER\")", "env.get(\"\")"),
    ] {
        require_code(&format!("mail: configured {{ {FIELDS}, user = {user}, pass = {pass} }}"), "S501");
    }
}

#[test]
fn every_configuration_field_has_a_checked_native_type() {
    for (original, replacement) in [
        ("host = \"localhost\"", "host = true"),
        ("port = 587", "port = \"587\""),
        ("from = \"sender@example.com\"", "from = 7"),
        ("allow = [\"example.com\"]", "allow = \"example.com\""),
        ("dry_run = true", "dry_run = \"true\""),
    ] {
        require_code(&format!("mail: configured {{ {} }}", FIELDS.replace(original, replacement)), "S103");
    }
    for field in ["tls = 1", "rate = \"100\"", "retries = false", "allow_plaintext = \"false\""] {
        require_code(&format!("mail: configured {{ {FIELDS}, {field} }}"), "S103");
    }
}

#[test]
fn static_ranges_modes_required_fields_and_unsupported_options_have_configuration_diagnostics() {
    for fields in [
        FIELDS.replace("host = \"localhost\", ", ""),
        FIELDS.replace("port = 587, ", ""),
        FIELDS.replace("from = \"sender@example.com\", ", ""),
        FIELDS.replace("allow = [\"example.com\"], ", ""),
        FIELDS.replace("587", "-1"),
        FIELDS.replace("587", "65536"),
        FIELDS.replace("dry_run = true", "dry_run = false"),
        FIELDS.replace("\"sender@example.com\"", "\"\""),
        FIELDS.replace("[\"example.com\"]", "[]"),
        FIELDS.replace("[\"example.com\"]", "[\"-example.com\"]"),
        format!("{FIELDS}, port = 465"),
        format!("{FIELDS}, rate = 0"),
        format!("{FIELDS}, retries = -1"),
        format!("{FIELDS}, tls = \"none\""),
        format!("{FIELDS}, allow_plaintext = true, tls = \"starttls\""),
        format!("{FIELDS}, user = env.get(\"USER\")"),
        format!("{FIELDS}, allow_plaintext = true, user = env.get(\"USER\"), pass = env.get(\"PASS\")"),
        format!("{FIELDS}, ca_file = \"roots.pem\""),
        format!("{FIELDS}, connection_pool = true"),
    ] {
        require_code(&format!("mail: configured {{ {fields} }}"), "S504");
    }
}

#[test]
fn mail_handles_require_initialization_complete_returns_and_type_preserving_assignments() {
    require_code("mail: uninitialized;", "S504");
    require_code("mail: invalid = false;", "S103");
    require_code(&format!("mail: configured {{ {FIELDS} }} json: invalid = configured;"), "S103");
    require_code(&format!("mail: configured {{ {FIELDS} }} configured = false;"), "S103");
    require_code(&format!("mail: configured {{ {FIELDS} }} >? configured;"), "S103");
    require_code("func incomplete(-> mail) { >! 1; }", "S103");
    require_code(&format!("mail: configured {{ {FIELDS} }} func incomplete(b: choose -> mail) {{ if (choose) then return configured; end }}"), "S103");
    require_code(&format!("mail: configured {{ {FIELDS} }} const mail: fixed = configured; fixed = configured;"), "S105");
    require_code(&format!("mail: mail {{ {FIELDS} }} >! mail.escape(\"x\");"), "S110");
}

#[test]
fn declaration_blocks_reject_decorative_semicolons() {
    let source = format!("mail: configured {{ {FIELDS} }};");
    let mut parser = Parser::new(&source);
    parser.parse_program();
    assert!(parser.has_error);
}
