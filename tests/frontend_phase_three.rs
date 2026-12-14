#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::process::{Command, Output};
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::opcode::TypeTag;

const MODES: &[&[&str]] = &[&["--no-jit"], &["--threshold=1", "--no-inline"]];

fn run(directory: &ArtifactDirectory, name: &str, source: &str, flags: &[&str]) -> Output {
    let file = directory.join(name);
    std::fs::write(&file, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_xcx"))
        .current_dir(directory)
        .args(flags)
        .arg(file)
        .output()
        .unwrap()
}

fn assert_lines(output: &Output, expected: &[&str]) {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        std::str::from_utf8(&output.stdout).unwrap().lines().collect::<Vec<_>>(),
        expected,
    );
}

fn assert_diagnostic(output: &Output, text: &str) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let stderr = std::str::from_utf8(&output.stderr).unwrap();
    assert!(!stdout.lines().any(|line| line == "ENTRY_EXECUTED"), "{output:?}");
    assert!(stdout.contains(text) || stderr.contains(text), "{output:?}");
}

#[test]
fn rejects_unclosed_definitions_in_entry_and_included_sources() {
    let directory = ArtifactDirectory::new("frontend_phase_three_closing_braces");
    for declaration in ["func incomplete() {\n>! 1;", "fiber incomplete() {\n>! 1;"] {
        assert_diagnostic(&run(&directory, "entry.xcx", declaration, &["--check"]), "Expected '}'");
        std::fs::write(directory.join("included.xcx"), declaration).unwrap();
        for flags in [&["--check"][..], &[][..]] {
            let entry = "include \"included.xcx\";\n>! \"ENTRY_EXECUTED\";\n";
            assert_diagnostic(&run(&directory, "entry.xcx", entry, flags), "Included source validation failed");
        }
    }
    directory.complete();
}

#[test]
fn qualifies_aliased_match_scrutinees_guards_and_bodies() {
    let directory = ArtifactDirectory::new("frontend_phase_three_match_include");
    std::fs::write(directory.join("included.xcx"), r#"
func selector(-> i) { return 7; }
func valid(i: n -> b) { return n == 7; }
func answer(-> i) { return 42; }
func accept(i: n -> i) { return n; }
func choose(-> i) {
    match selector()
        when 1 | 5,,9 if (valid(7))
            return accept(answer());
        else
            return answer() - 1;
    end
}
"#).unwrap();
    let entry = "include \"included.xcx\" as sample;\n>! sample.choose();\n";
    for flags in MODES {
        assert_lines(&run(&directory, "entry.xcx", entry, flags), &["42"]);
    }
    directory.complete();
}

#[test]
fn top_level_match_preserves_user_variables_and_evaluates_the_selector_once() {
    let directory = ArtifactDirectory::new("frontend_phase_three_match_locals");
    let source = r#"
i: __match_tmp = 41;
i: calls = 0;
func selector(-> i) {
    calls = calls + 1;
    return 7;
}

i: result = match selector()
    when 1 | 5,,9 if (false) 99;
    when bound if (bound == 7) bound + 1;
    else 0;
end
>! __match_tmp;
>! calls;
>! result;
"#;
    for flags in MODES {
        assert_lines(&run(&directory, "entry.xcx", source, flags), &["41", "1", "8"]);
    }
    directory.complete();
}

#[test]
fn both_call_forms_validate_declared_parameter_types() {
    let directory = ArtifactDirectory::new("frontend_phase_three_parameter_types");
    for call in ["accept(\"wrong\");", "i: answer = accept(\"wrong\");"] {
        let source = format!("func accept(i: n -> i) {{ return n; }}\n{call}\n");
        assert_diagnostic(&run(&directory, "entry.xcx", &source, &["--check"]), "S103");
    }
    directory.complete();
}

#[test]
fn direct_and_hir_chunks_have_the_same_parameter_metadata() {
    let mut parser = Parser::new(r#"
func hir_function(i: number, s: label -> i) { return number; }
if (true) then
    func ast_function(i: number, s: label -> i) { return number; }
    fiber ast_fiber(i: number, s: label -> i) { yield number; return number; }
end
"#);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    let (_, constants, functions) = Compiler::new().try_compile(&program, &mut interner).unwrap();
    for name in ["hir_function", "ast_function", "ast_fiber"] {
        let chunk = functions.iter().find(|chunk| chunk.name == name).unwrap();
        assert_eq!(chunk.param_types, [TypeTag::Int, TypeTag::String]);
    }
    for value in constants.iter() {
        unsafe { value.dec_ref(); }
    }
}

#[test]
fn compatible_argument_tags_are_preserved_at_native_call_boundaries() {
    let directory = ArtifactDirectory::new("frontend_phase_three_native_parameter_tags");
    let source = r#"
func converted(f: number -> f) { return number + 0.5; }
func invoke(-> f) { return converted(2); }
func actual_type(f: number -> s) { return number.type(); }
func accepts_json(json: item -> s) { return item.type(); }
if (true) then
    func nested(f: number -> f) { return number + 0.5; }
    >! nested(2);
    >! nested(2.0);
end
>! converted(2);
>! invoke();
>! actual_type(2);
s: text = "owned";
>! accepts_json(text);
>! text;
"#;
    for flags in MODES {
        assert_lines(&run(&directory, "entry.xcx", source, flags), &[
            "2.5", "2.5", "2.5", "2.5", "int", "string", "owned",
        ]);
    }
    directory.complete();
}

#[test]
fn wide_positional_and_named_table_methods_preserve_all_arguments() {
    let directory = ArtifactDirectory::new("frontend_phase_three_method_arguments");
    let columns = (0..20).map(|n| format!("col_{n} :: i")).collect::<Vec<_>>().join(", ");
    let positional = (0..20).map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    let named = (0..20).rev().map(|n| format!("col_{n} = {}", n + 20)).collect::<Vec<_>>().join(", ");
    let source = format!(r#"
table: records {{ columns = [{columns}] rows = [EMPTY] }}
records.insert({positional});
func insert_named() {{
    records.insert({named});
}}
insert_named();
>! records[0].col_0;
>! records[0].col_19;
>! records[1].col_0;
>! records[1].col_19;
"#);
    for flags in MODES {
        assert_lines(&run(&directory, "entry.xcx", &source, flags), &["0", "19", "20", "39"]);
    }
    directory.complete();
}

#[test]
fn string_search_uses_code_points_in_both_execution_modes() {
    let directory = ArtifactDirectory::new("frontend_phase_three_string_search");
    let source = r#"
func first(s: text, s: needle -> i) { return text.indexOf(needle); }
func last(s: text, s: needle -> i) { return text.lastIndexOf(needle); }
s: haystack = "é😀x😀";
>! first(haystack, "😀");
>! last(haystack, "😀");
>! haystack.slice(first(haystack, "x"), last(haystack, "😀"));
>! first(haystack, "");
>! last(haystack, "");
>! first(haystack, "missing");
"#;
    for flags in MODES {
        assert_lines(&run(&directory, "entry.xcx", source, flags), &["1", "3", "x", "0", "4", "-1"]);
    }
    directory.complete();
}
