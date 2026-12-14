#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use rusqlite::Connection;
use std::process::{Command, Output};

const MODES: &[&[&str]] = &[&["--no-jit"], &["--threshold=1"]];

fn run(directory: &ArtifactDirectory, name: &str, source: &str, flags: &[&str]) -> Output {
    let path = directory.join(name);
    std::fs::write(&path, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags).arg(path).current_dir(directory).output().unwrap()
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).unwrap()
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

#[test]
fn database_opens_on_use_and_applies_read_only_and_busy_timeout() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("sqlite_connection_options");
        let idle = run(&directory, "unused.xcx", r#"
database: app { engine = "sqlite", path = "unused.sqlite" }
>! app.isOpen();
app.close();
"#, flags);
        assert!(idle.status.success(), "{flags:?}: {idle:?}");
        assert_eq!(stdout(&idle).trim(), "false");
        assert!(!directory.join("unused.sqlite").exists());

        let path = directory.join("existing.sqlite");
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE records (id INTEGER);").unwrap();
        let query = run(&directory, "options.xcx", r#"
func timeout_value(-> i) { return 47; }
database: app { engine = "sqlite", readonly = true, path = "existing.sqlite", timeout = timeout_value() }
>! app.isOpen();
>! app.queryRaw("PRAGMA busy_timeout");
>! app.isOpen();
fiber reject_readonly_write(-> i) {
    yield app.exec("INSERT INTO records VALUES (1)");
    return 1;
on halt.error as failure;
    if (NOT (failure HAS "readonly")) then halt.fatal >! failure; end
    >! "READONLY_REJECTED";
end
}
fiber:i: readonly_attempt = reject_readonly_write();
readonly_attempt.next();
>! app.queryRaw("SELECT COUNT(*) AS n FROM records");
app.close();
>! app.isOpen();
"#, flags);
        assert!(query.status.success(), "{flags:?}: {query:?}");
        assert_eq!(stdout(&query).lines().collect::<Vec<_>>(),
            ["false", "[{\"timeout\":47}]", "true", "READONLY_REJECTED", "[{\"n\":0}]", "false"]);
        assert!(stderr(&query).contains("R403:"), "{query:?}");
        directory.complete();
    }
}

#[test]
fn typed_and_raw_reads_abort_on_sqlite_step_errors() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("sqlite_step_errors");
        for (name, method) in [("raw", "queryRaw("), ("typed", "query(records, ")] {
            let source = format!(r#"
database: app {{ engine = "sqlite", path = ":memory:" }}
table: records {{ columns = [n :: i] rows = [EMPTY] }}
>! "BEFORE";
>! app.{method}"SELECT 1 AS n UNION ALL SELECT abs(-9223372036854775808)");
>! "AFTER";
"#);
            let output = run(&directory, &format!("{name}.xcx"), &source, flags);
            assert_eq!(output.status.code(), Some(1), "{flags:?}: {output:?}");
            assert_eq!(stdout(&output).trim(), "BEFORE", "{flags:?}");
            assert!(stderr(&output).contains("R403:"), "{flags:?}: {output:?}");
        }
        directory.complete();
    }
}

#[test]
fn typed_projection_and_compound_predicates_are_preserved() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("sqlite_typed_projection");
        let output = run(&directory, "read.xcx", r#"
database: app { engine = "sqlite", path = ":memory:" }
table: records { columns = [id :: i @pk, enabled :: b] rows = [EMPTY] }
app.sync(records);
app.exec("INSERT INTO records VALUES (1, 0), (2, 1), (3, 1)");
func bounded_count(i: lower -> i) {
    table: selected = app.fetch(records.where(id >= lower AND id < 3));
    return selected.count();
}
>! bounded_count(2);
table: projected = app.query(records, "SELECT enabled, id FROM records WHERE id = 2");
>! projected.toJson();
>! app.queryRaw("SELECT enabled, id FROM records WHERE id = 2");
"#, flags);
        assert!(output.status.success(), "{flags:?}: {output:?}");
        assert_eq!(stdout(&output).lines().collect::<Vec<_>>(),
            ["1", "[{\"enabled\":true,\"id\":2}]", "[{\"enabled\":1,\"id\":2}]"]);

        let unsupported = run(&directory, "unsupported-filter.xcx", r#"
database: app { engine = "sqlite", path = ":memory:" }
table: records { columns = [id :: i @pk] rows = [EMPTY] }
app.sync(records);
>! app.fetch(records.where(id + 1 > 2));
>! "AFTER";
"#, flags);
        assert_eq!(unsupported.status.code(), Some(1), "{flags:?}: {unsupported:?}");
        assert!(stdout(&unsupported).is_empty(), "{flags:?}: {unsupported:?}");
        assert!(stderr(&unsupported).contains("R414:"), "{flags:?}: {unsupported:?}");
        directory.complete();
    }
}

#[test]
fn sqlite_enforces_foreign_keys_and_sync_checks_existing_schema() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("sqlite_foreign_keys");
        let output = run(&directory, "new-schema.xcx", r#"
database: app { engine = "sqlite", path = "new.sqlite" }
table: parents { columns = [id :: i @pk] rows = [EMPTY] }
table: children { columns = [id :: i @pk, parent_id :: i @fk(parents.id)] rows = [EMPTY] }
app.sync(parents);
app.sync(children);
app.exec("INSERT INTO parents VALUES (1)");
app.exec("INSERT INTO children VALUES (1, 1)");
fiber reject_foreign_key(-> i) {
    yield app.exec("INSERT INTO children VALUES (2, 7)");
    return 1;
on halt.error as failure;
    if (NOT (failure HAS "FOREIGN KEY constraint failed")) then halt.fatal >! failure; end
    >! "FOREIGN_KEY_REJECTED";
end
}
fiber:i: foreign_key_attempt = reject_foreign_key();
foreign_key_attempt.next();
>! app.queryRaw("SELECT COUNT(*) AS n FROM children");
"#, flags);
        assert!(output.status.success(), "{flags:?}: {output:?}");
        assert_eq!(stdout(&output).trim().replace('\r', ""), "FOREIGN_KEY_REJECTED\n[{\"n\":1}]");
        assert!(stderr(&output).contains("FOREIGN KEY constraint failed"), "{output:?}");

        Connection::open(directory.join("old.sqlite")).unwrap()
            .execute_batch("CREATE TABLE children (id INTEGER PRIMARY KEY, parent_id INTEGER);").unwrap();
        let output = run(&directory, "old-schema.xcx", r#"
database: app { engine = "sqlite", path = "old.sqlite" }
table: children { columns = [id :: i @pk, parent_id :: i @fk(parents.id)] rows = [EMPTY] }
app.sync(children);
>! "AFTER";
"#, flags);
        assert_eq!(output.status.code(), Some(1), "{flags:?}: {output:?}");
        assert!(stderr(&output).contains("lacks the foreign key"), "{output:?}");
        assert!(stdout(&output).is_empty(), "{output:?}");
        directory.complete();
    }
}

#[test]
fn a_rejected_bound_insert_does_not_publish_the_candidate_row() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("sqlite_bound_insert");
        let output = run(&directory, "insert.xcx", r#"
database: app { engine = "sqlite", path = ":memory:" }
table: records { columns = [id :: i @pk, label :: s] rows = [EMPTY] }
app.sync(records);
records.insert(1, "accepted");
fiber attempt_duplicate() {
    records.insert(1, "rejected");
    >! "AFTER_REJECTION";
on halt.error as message;
    >! records.toJson();
end
}
fiber: action = attempt_duplicate();
while (NOT action.isDone()) do
    action.run();
end
>! app.queryRaw("SELECT id, label FROM records");
"#, flags);
        assert!(output.status.success(), "{flags:?}: {output:?}");
        assert_eq!(stdout(&output).lines().collect::<Vec<_>>(),
            ["[{\"id\":1,\"label\":\"accepted\"}]", "[{\"id\":1,\"label\":\"accepted\"}]"]);
        assert!(stderr(&output).contains("R403:"), "{output:?}");
        directory.complete();
    }
}
