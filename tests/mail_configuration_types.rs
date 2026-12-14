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

#[test]
fn integer_configuration_fields_reject_native_floats_and_dates() {
    for field in ["port", "rate", "retries"] {
        for value in ["1.0", "date.now()"] {
            let fields = if field == "port" { FIELDS.replace("port = 587", &format!("port = {value}")) }
                else { format!("{FIELDS}, {field} = {value}") };
            let source = format!("func configure_mail(-> mail) {{ mail: configured {{ {fields} }} return configured; }}");
            let errors = diagnostics(&source);
            assert_eq!(errors.len(), 1, "{source}: {errors:?}");
            assert!(errors[0].contains("[S103]"), "{source}: {errors:?}");
        }
    }
}

#[test]
fn allowlist_requires_an_array_of_strings_when_native_types_are_known() {
    for (declaration, value) in [
        ("set:S: domains {\"example.com\"}", "domains"),
        ("array:i: domains {1, 2}", "domains"),
        ("array:b: domains {true}", "domains"),
    ] {
        let fields = FIELDS.replace("allow = [\"example.com\"]", &format!("allow = {value}"));
        let source = format!("{declaration} mail: configured {{ {fields} }}");
        let errors = diagnostics(&source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(errors[0].contains("[S103]"), "{source}: {errors:?}");
    }
}

#[test]
fn dynamic_json_fields_remain_runtime_checked_and_native_valid_fields_compile() {
    for fields in [
        format!("{FIELDS}, rate = 1, retries = 3"),
        FIELDS.replace("allow = [\"example.com\"]", "allow = domains"),
        "host = data.get(\"host\"), port = data.get(\"port\"), from = data.get(\"from\"), allow = data.get(\"allow\"), rate = data.get(\"rate\"), retries = data.get(\"retries\"), dry_run = data.get(\"dry_run\")".to_owned(),
    ] {
        let source = format!("json: data <<< {{}} >>>; array:json: domains; mail: configured {{ {fields} }}");
        assert!(diagnostics(&source).is_empty(), "{source}");
    }
    let source = "i: count = 1.0; i: epoch = date.now(); array:s: domains {\"example.com\"} set:S: distinct = domains;";
    assert!(diagnostics(source).is_empty(), "generic compatibility changed");
}
