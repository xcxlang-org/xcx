//! Diagnostics must attribute errors in included modules to the file
//! that contains them. Before span file ids, a sema error at
//! `helper.xcx:6` was rendered from the main file's identically
//! numbered line (inherited from 4.4).

use xcx::compiler::Compiler;
use xcx::frontend::parser::expander::Expander;
use xcx::frontend::parser::Parser;
use xcx::sema::error::type_error::TypeError;
use xcx::sema::{Checker, SymbolTable};

fn check_multi_file(name: &str, main_source: &str, helper_source: &str) -> Vec<TypeError> {
    let dir = std::env::temp_dir().join(format!("xcx_span_test_{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("helper.xcx"), helper_source).unwrap();

    let mut parser = Parser::new(main_source);
    let program = parser.parse_program();
    assert!(!parser.has_error, "syntax errors in main source");
    let mut interner = parser.into_interner();

    let mut expander = Expander::new(&mut interner);
    let mut program = expander.expand(program, &dir).expect("expansion failed");
    let _files = expander.file_sources.clone();

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);

    let (_main_chunk, _constants, _functions) = Compiler::new().compile(&program, &mut interner);
    let _ = _main_chunk;
    std::fs::remove_dir_all(&dir).ok();
    errors
}

#[test]
fn error_in_included_file_carries_its_file_id() {
    let main_src = r#"
include "helper.xcx";

func main() {
    >! "main";
}
main();
"#;
    let helper_src = r#"--- line 1
--- line 2
--- line 3
--- line 4
func boom(i: x -> i) {
    return x + NOT_A_THING;
}
"#;
    let errors = check_multi_file("included", main_src, helper_src);
    assert!(!errors.is_empty(), "expected a sema error from the helper");
    let err = &errors[0];
    assert_eq!(err.span.file, 1, "error must attribute to the included file (id 1)");
    assert_eq!(err.span.line, 6, "error must carry the helper's own line number");
}

#[test]
fn main_file_errors_keep_file_zero() {
    let main_src = r#"
func main() {
    >! MAIN_ONLY_UNDEFINED;
}
main();
"#;
    let errors = check_multi_file("main_only", main_src, "func helper_ok() {\n    return 1;\n}\n");
    assert!(!errors.is_empty(), "expected a sema error from the main file");
    assert_eq!(errors[0].span.file, 0, "main-file errors must stay on file id 0");
}
