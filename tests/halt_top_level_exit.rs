use std::process::Command;

fn run_source(name: &str, source: &str, no_jit: bool) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_halt_exit_{}_{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{}.xcx", name));
    std::fs::write(&file, source).unwrap();

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xcx"));
    if no_jit {
        cmd.arg("--no-jit");
    }
    cmd.arg(&file);
    let out = cmd.output().expect("failed to spawn xcx");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn both_modes(name: &str, source: &str) -> Vec<(&'static str, (i32, String, String))> {
    vec![
        ("jit", run_source(name, source, false)),
        ("no-jit", run_source(name, source, true)),
    ]
}

const TOP_LEVEL_UNCAUGHT: &str = r#"
>! "before";
halt.error >! "boom";
>! "after";
"#;

#[test]
fn uncaught_user_halt_at_top_level_fails_the_process() {
    for (mode, (code, stdout, stderr)) in both_modes("top_uncaught", TOP_LEVEL_UNCAUGHT) {
        assert_eq!(code, 1, "[{mode}] uncaught halt.error must exit 1: {stdout}\n{stderr}");
        assert!(stdout.contains("before"), "[{mode}] pre-halt output missing: {stdout}");
        assert!(!stdout.contains("after"), "[{mode}] post-halt code must not run: {stdout}");
        assert!(stderr.contains("XCX Error: boom"), "[{mode}] halt message missing: {stderr}");
        assert!(
            stderr.contains("Process failed with 1 errors."),
            "[{mode}] the tally line must report the unrecovered halt: {stderr}"
        );
    }
}

const CAUGHT_USER_HALT: &str = r#"
fiber worker() {
    halt.error >! "boom";
on halt.error as e;
    >! "handled: " + e;
end
}
for v in worker() do
    >! s(v);
end
>! "after: normal exit";
"#;

#[test]
fn caught_user_halt_exits_normally() {
    for (mode, (code, stdout, stderr)) in both_modes("caught", CAUGHT_USER_HALT) {
        assert_eq!(code, 0, "[{mode}] a caught halt must not fail the process: {stdout}\n{stderr}");
        assert!(stdout.contains("handled: boom"), "[{mode}] the arm must run: {stdout}");
        assert!(stdout.contains("after: normal exit"), "[{mode}] the run must continue: {stdout}");
    }
}

const RERAISE_UNCAUGHT: &str = r#"
func raise() {
    halt.error >! "original";
}
fiber f3() {
    raise();
    yield 1;
on halt.error as e;
    halt.error >! "reraised: " + e;
end
}
for v in f3() do
    >! s(v);
end
>! "AFTER_RERAISE";
"#;

#[test]
fn uncaught_reraise_fails_identically_in_both_backends() {
    for (mode, (code, stdout, stderr)) in both_modes("reraise", RERAISE_UNCAUGHT) {
        assert!(stderr.contains("reraised: original"), "[{mode}] payload must ride along: {stderr}");
        assert_eq!(code, 1, "[{mode}] an unhandled re-raise must fail the process: {stdout}\n{stderr}");
        assert!(!stdout.contains("AFTER_RERAISE"), "[{mode}] the caller must stop: {stdout}");
        assert!(
            stderr.contains("Process failed with 1 errors."),
            "[{mode}] the unhandled re-raise must be counted once: {stderr}"
        );
    }
}
