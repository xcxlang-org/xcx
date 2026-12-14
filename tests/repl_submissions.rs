use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn functions_and_suspended_fibers_survive_submissions() {
    let input = concat!(
        "func label(-> s) { return \"from the first block\"; }\n",
        "fiber producer(-> s) { yield label(); yield \"resumed\"; return \"done\"; }\n",
        "fiber:s: pending = producer();\n",
        ">! pending.next();\n",
        "s: new_value = \"a new constant\";\n",
        ">! pending.next();\n",
        "func read_label(-> s) { return label(); }\n",
        ">! read_label();\n",
        ">! pending.next();\n",
        "!reset\n",
        "func label(-> s) { return \"fresh session\"; }\n",
        ">! label();\n",
        "!exit\n",
    );

    for mode in ["--no-jit", "--threshold=1"] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg(mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success() && stderr.is_empty(), "{mode}\n{stdout}\n{stderr}");
        assert_eq!(
            stdout.lines().skip(3).collect::<Vec<_>>(),
            ["from the first block", "resumed", "from the first block", "done", "Session reset.", "fresh session", "Goodbye!"],
            "{mode}",
        );
    }
}
