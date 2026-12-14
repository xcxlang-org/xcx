use xcx::frontend::ast::{Program, StmtKind, Type};
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};

fn check(source: &str) -> (Program, Vec<String>) {
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    assert!(!parser.has_error, "unexpected syntax error: {source}");
    let interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    (program, errors.iter().map(|error| error.kind.to_diagnostic_message()).collect())
}

#[test]
fn bare_map_initializers_resolve_key_and_value_types_before_codegen() {
    let source = include_str!("fixtures/runtime/map_result_inference.xcx");
    let (program, errors) = check(source);
    assert!(errors.is_empty(), "{errors:?}");
    let maps: Vec<_> = program.stmts.iter().filter_map(|statement| {
        if let StmtKind::VarDecl { ty, .. } = &statement.kind {
            if matches!(**ty, Type::Map(_, _)) { return Some((**ty).clone()); }
        }
        None
    }).collect();
    assert_eq!(maps, vec![
        Type::Map(Box::new(Type::String), Box::new(Type::String)),
        Type::Map(Box::new(Type::String), Box::new(Type::String)),
        Type::Map(Box::new(Type::Int), Box::new(Type::String)),
    ]);
    let (_, errors) = check(&format!("{source}\n>! result.get(7);\n"));
    assert_eq!(errors.iter().filter(|error| error.starts_with("[S103]")).count(), 1, "{errors:?}");
}

#[test]
fn synchronous_functions_and_yielded_fibers_share_sql_parameter_rules() {
    let (_, errors) = check(r#"
database: db { engine = "sqlite", path = ":memory:" }
func load(-> json) {
    return db.queryRaw("SELECT 1 AS value");
}
fiber read() {
    json: value = yield db.queryRaw("SELECT 1 AS value", []);
}
yield db.exec("CREATE TABLE entries (id INTEGER)", []);
"#);
    assert!(errors.is_empty(), "{errors:?}");
    let (_, errors) = check(r#"
database: db { engine = "sqlite", path = ":memory:" }
fiber read() {
    json: value = db.queryRaw("SELECT 1 AS value");
}
"#);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("must be yielded inside a fiber"), "{errors:?}");
}

#[test]
fn top_level_database_yields_do_not_allow_plain_value_yields() {
    let (_, errors) = check(r#"
database: db { engine = "sqlite", path = ":memory:" }
yield db.queryRaw("SELECT 1 AS value");
yield 7;
"#);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("[S208]"), "{errors:?}");
}

#[test]
fn contextual_name_assignment_still_enforces_no_shadowing() {
    let (_, errors) = check(r#"
json: rows <<< [] >>>;
rows = <<< [1] >>>;
if (true) then
    json: rows <<< [] >>>;
end
"#);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("[S102]"), "{errors:?}");
}
