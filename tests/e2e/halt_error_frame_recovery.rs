use std::process::Command;

fn run_halt_recovery(tag: &str, engine_flag: Option<&str>) -> (String, String, bool) {
    let src = r#"
func divide(i: a, i: b -> i) {
    if (b == 0) then
        halt.error >! "Division by zero!";
        return 0;
    end
    return a / b;
}
func greet_or_fail(i: mode -> s) {
    if (mode == 0) then
        halt.error >! "greet failed";
        return "x";
    end
    return "hi";
}
fiber recover_integer(-> i) {
    i: computed = divide(5, 0);
    return computed;
on halt.error as integer_message;
    if (integer_message != "Division by zero!") then
        halt.error >! integer_message;
    end
    yield 0;
end
}
fiber recover_string(-> s) {
    s: computed = greet_or_fail(0);
    return computed;
on halt.error as string_message;
    if (string_message != "greet failed") then
        halt.error >! string_message;
    end
    yield "";
end
}
>! "INT_OK=" + s(divide(10, 2));
fiber:i: integer_recovery = recover_integer();
i: integer_replacement = integer_recovery.next();
>! "INT_REC=" + s(integer_replacement);
integer_recovery.next();
fiber:s: string_recovery = recover_string();
s: string_replacement = string_recovery.next();
>! "STR_REC=[" + string_replacement + "]";
string_recovery.next();
"#;

    let dir = std::env::temp_dir().join("xcx_halt_error_recovery_test");
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join(format!("halt_recovery_{}.xcx", tag));
    std::fs::write(&file, src).expect("write temp xcx source");

    let exe = env!("CARGO_BIN_EXE_xcx");
    let mut cmd = Command::new(exe);
    if let Some(flag) = engine_flag {
        cmd.arg(flag);
    }
    cmd.arg(&file);
    let out = cmd.output().expect("failed to run xcx binary");

    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    (stdout, stderr, out.status.success())
}

fn assert_halt_recovery_output(stdout: &str) {
    assert!(
        stdout.contains("INT_OK=5"),
        "normal call path broken; stdout: {}",
        stdout
    );
    assert!(
        stdout.contains("INT_REC=0"),
        "explicit integer recovery must yield 0; stdout: {}",
        stdout
    );
    assert!(
        stdout.contains("STR_REC=[]"),
        "explicit string recovery must yield an empty string; stdout: {}",
        stdout
    );
    assert!(
        !stdout.contains("INT_REC=false"),
        "recovered call returned the untyped false (type hole); stdout: {}",
        stdout
    );
}

#[test]
fn explicit_halt_recovery_yields_typed_replacements() {
    let (stdout, stderr, success) = run_halt_recovery("jit", None);
    assert!(success, "xcx exited with failure: {stdout}\n{stderr}");
    assert_halt_recovery_output(&stdout);
    assert!(stderr.contains("Division by zero!") && stderr.contains("greet failed"), "{stderr}");
    assert!(!stderr.contains("Process failed"), "{stderr}");
}

#[test]
fn explicit_halt_recovery_yields_typed_replacements_no_jit() {
    let (stdout, stderr, success) = run_halt_recovery("nojit", Some("--no-jit"));
    assert!(success, "xcx exited with failure: {stdout}\n{stderr}");
    assert_halt_recovery_output(&stdout);
    assert!(stderr.contains("Division by zero!") && stderr.contains("greet failed"), "{stderr}");
    assert!(!stderr.contains("Process failed"), "{stderr}");
}
