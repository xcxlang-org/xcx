#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::process::Command;

#[test]
fn save_reports_the_last_written_row_across_sqlite_key_types() {
    let source = r#"
database: db { engine = "sqlite", path = ":memory:" }
table: records { columns = [code :: s @pk, rowid :: s, name :: s] rows = [EMPTY] }
records.add(code = "new", rowid = "shadow", name = "inserted");
records.add(code = "change", rowid = "shadow", name = "updated");
yield db.exec("CREATE TABLE records (code TEXT PRIMARY KEY, rowid TEXT, name TEXT)");
yield db.exec("INSERT INTO records (_rowid_, code, rowid, name) VALUES (42, 'change', 'shadow', 'old'), (7, 'other', 'shadow', 'original')");
yield db.save(records) as batch;
>! "Batch: " + s(batch.affected) + "/" + s(batch.insertId);
>! db.queryRaw("SELECT code, name FROM records ORDER BY code");

table: by_integer { columns = [id :: i @pk, name :: s] rows = [EMPTY] }
by_integer.add(id = 9, name = "updated");
yield db.exec("CREATE TABLE by_integer (id INTEGER PRIMARY KEY, name TEXT) WITHOUT ROWID");
yield db.exec("INSERT INTO by_integer VALUES (9, 'old')");
yield db.save(by_integer) as integer_key;
>! "Integer key: " + s(integer_key.affected) + "/" + s(integer_key.insertId);

table: by_text { columns = [code :: s @pk, name :: s] rows = [EMPTY] }
by_text.add(code = "change", name = "updated");
yield db.exec("CREATE TABLE by_text (code TEXT PRIMARY KEY, name TEXT) WITHOUT ROWID");
yield db.exec("INSERT INTO by_text VALUES ('change', 'old')");
yield db.save(by_text) as text_key;
>! "Text key: " + s(text_key.affected) + "/" + s(text_key.insertId);
>! db.queryRaw("SELECT code, name FROM by_text");
"#;
    let directory = ArtifactDirectory::new("sqlite_save_result");
    let path = directory.join("save.xcx");
    std::fs::write(&path, source).unwrap();
    for flag in ["--no-jit", "--threshold=1"] {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg(flag)
            .arg(&path)
            .current_dir(&directory)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flag}: {output:?}");
        assert!(output.stderr.is_empty(), "{flag}: {output:?}");
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        assert_eq!(
            stdout.lines().collect::<Vec<_>>(),
            [
                "Batch: 2/42",
                r#"[{"code":"change","name":"updated"},{"code":"new","name":"inserted"},{"code":"other","name":"original"}]"#,
                "Integer key: 1/9",
                "Text key: 1/0",
                r#"[{"code":"change","name":"updated"}]"#,
            ],
            "{flag}",
        );
    }
    directory.complete();
}
