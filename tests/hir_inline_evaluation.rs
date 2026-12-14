#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::process::Command;

const SOURCE: &str = r#"
i: checks = 0;
i: counter = 2;

func counted_condition(-> b) {
    checks = checks + 1;
    return checks < 3;
}

func count_iterations(-> i) {
    i: iterations = 0;
    while (counted_condition()) do
        iterations = iterations + 1;
        if (iterations == 5) then
            break;
        end
    end
    return iterations;
}

func unused_branch(-> b) {
    >! "EVALUATED_ELSEIF";
    return true;
}

func select_branch() {
    if (true) then
        >! "FIRST_BRANCH";
    elseif (unused_branch()) then
        >! "SECOND_BRANCH";
    end
}

func advance(-> i) {
    counter = 4;
    return 1;
}

func read_and_add(-> i) {
    return counter * 10 + advance();
}

>! count_iterations();
>! checks;
select_branch();
>! read_and_add();
>! counter;
"#;

#[test]
fn inline_calls_keep_their_evaluation_site() {
    let directory = ArtifactDirectory::new("hir_inline_evaluation");
    let input = directory.join("program.xcx");
    std::fs::write(&input, SOURCE).unwrap();

    let modes: &[&[&str]] = &[
        &["--no-jit"],
        &["--no-jit", "--no-inline"],
        &["--threshold=1"],
        &["--threshold=1", "--no-inline"],
    ];
    for flags in modes {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .current_dir(&directory)
            .arg(&input)
            .args(*flags)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flags:?}: {:?}", output);
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().replace('\r', ""),
            "2\n3\nFIRST_BRANCH\n21\n4\n",
            "{flags:?}",
        );
        assert!(output.stderr.is_empty(), "{flags:?}: {:?}", output.stderr);
    }

    let dump = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .current_dir(&directory)
        .arg(&input)
        .arg("--bytecode")
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let dump = String::from_utf8(dump.stdout).unwrap();
    for function in ["count_iterations", "select_branch", "read_and_add"] {
        let (_, chunk) = dump.split_once(&format!("({function}) ===")).unwrap();
        let chunk = chunk.split("=== BYTECODE DUMP").next().unwrap();
        assert!(
            !chunk.lines().any(|line| line.contains(": Call {")),
            "Expected {function} to contain an inlined call: {chunk}",
        );
    }
    directory.complete();
}
