#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::{fs, process::Command};

#[test]
fn sqlite_filters_capture_global_and_local_values() {
    let directory = ArtifactDirectory::new("sql_global_predicates");
    let script = directory.join("predicates.xcx");
    fs::write(&script, r#"
database: app { engine = "sqlite", path = ":memory:" }
table: records { columns = [id :: i @pk, label :: s] rows = [EMPTY] }
app.sync(records);
app.exec("INSERT INTO records VALUES (1, 'blue'), (2, 'blue'), (3, 'red')");
i: lower = 2;
s: target_label = "blue";

func selected_count(i: upper -> i) {
    table: selected = app.fetch(records).where(id >= lower AND id <= upper AND label == target_label);
    return selected.count();
}

func count_by_column(-> i) {
    table: selected = app.fetch(records).where(id == 1);
    return selected.count();
}

>! selected_count(3);
lower = 1;
>! selected_count(3);
yield app.remove(records).where(id > lower);
>! app.queryRaw("SELECT id FROM records");
i: id = 0;
func forward_count(-> i) {
    return count_by_column();
}
>! forward_count();
"#).unwrap();

    for flags in [&["--no-jit"][..], &["--threshold=1"][..], &["--threshold=1", "--no-inline"][..]] {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags)
            .arg(&script)
            .current_dir(&directory)
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success() && stderr.is_empty(), "{flags:?}\n{stdout}\n{stderr}");
        assert_eq!(stdout.lines().collect::<Vec<_>>(), ["1", "2", "[{\"id\":1}]", "1"], "{flags:?}");
    }
    directory.complete();
}
