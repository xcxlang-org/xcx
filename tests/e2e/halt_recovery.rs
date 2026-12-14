//! Halt-recovery parity and regression suite (`on halt.level` arms).
//!
//! Every scenario runs the SAME program through the real binary in both
//! execution modes (JIT and `--no-jit`) and asserts identical, correct
//! behavior — the parity gate from the halt-recovery roadmap (phase 5).

use std::process::Command;

/// Runs `source` in the given mode, returns (exit code, stdout, stderr).
fn run_mode(name: &str, source: &str, no_jit: bool, envs: &[(&str, &str)]) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_halt_recovery_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join(format!("{name}.xcx"));
    std::fs::write(&file, source).expect("write temp xcx source");

    let exe = env!("CARGO_BIN_EXE_xcx");
    let mut cmd = Command::new(exe);
    if no_jit {
        cmd.arg("--no-jit");
    }
    cmd.arg(&file);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("failed to run xcx binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn both_modes(name: &str, source: &str) -> Vec<(i32, String, String)> {
    vec![
        run_mode(&format!("{name}_jit"), source, false, &[]),
        run_mode(&format!("{name}_nojit"), source, true, &[]),
    ]
}

const WARM_SOURCE: &str = r#"
func deep_fail(i: n) {
    if (n >= 5) then
        halt.error >! "warm boom";
    end
}

fiber w(i: n) {
    deep_fail(n);
    yield "pass";
on halt.error as e;
    yield "caught: " + e;
end
}

i: pass = 0;
i: caught = 0;
i: k = 0;
while (k < 60) do
    for v in w(k) do
        if (v == "pass") then
            pass = pass + 1;
        end
        if (v HAS "caught") then
            caught = caught + 1;
        end
    end
    k = k + 1;
end
>! "pass=" + s(pass) + " caught=" + s(caught);
"#;

/// The core phase-4 gate: iterations 0–4 pass (deep_fail cold), iterations
/// 5–59 halt from the WARM JIT callee — recovery must land in both modes
/// with identical counts, and the payload must be bound correctly.
#[test]
fn warm_path_recovery_is_identical_across_backends() {
    for (mode, res) in both_modes("warm", WARM_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] must exit cleanly: {stdout}\n{stderr}");
        assert!(
            stdout.contains("pass=5 caught=55"),
            "[{mode}] warm-path recovery counts wrong: {stdout}"
        );
    }
}

const PADLESS_MIDDLE_SOURCE: &str = r#"
func deep_fail() {
    halt.error >! "deep halt";
}
func middle() {
    deep_fail();
    >! "MID-AFTER";
}
i: r = 0;
fiber f() {
    middle();
    yield 1;
on halt.error as e;
    r = 9;
    yield 9;
end
}
for v in f() do
    >! s(v);
end
if (r == 9) then
    >! "RECOVERED";
end
"#;

/// A padless frame between the halting callee and the padded fiber must
/// abort at the halt (its post-call code must not run) in BOTH backends —
/// this is the exact divergence case that motivated the abort epilogue.
#[test]
fn padless_middle_frame_aborts_identically() {
    for (mode, res) in both_modes("padmid", PADLESS_MIDDLE_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] must exit cleanly: {stdout}\n{stderr}");
        assert!(
            !stdout.contains("MID-AFTER"),
            "[{mode}] post-halt code in the padless middle frame must not run: {stdout}"
        );
        assert!(
            stdout.contains("RECOVERED"),
            "[{mode}] the fiber's recovery arm must have run: {stdout}"
        );
    }
}

const FATAL_SOURCE: &str = r#"
func die() {
    halt.fatal >! "fatal cleanup test";
}
fiber f2() {
    die();
    yield 1;
on halt.fatal;
    >! "CLEANUP-RAN";
end
}
for v in f2() do
    >! s(v);
end
"#;

/// A fatal arm runs its cleanup and the process still terminates with the
/// fatal message — a fatal arm cannot swallow the halt.
#[test]
fn fatal_arm_cleans_up_then_terminates() {
    for (mode, res) in both_modes("fatal", FATAL_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_ne!(code, 0, "[{mode}] a fatal must terminate the process: {stdout}");
        assert!(
            stdout.contains("CLEANUP-RAN"),
            "[{mode}] the fatal arm's cleanup must run before termination: {stdout}"
        );
        assert!(
            stderr.contains("XCX Fatal: fatal cleanup test"),
            "[{mode}] the fatal message must be printed exactly where the fatal surfaces: {stderr}"
        );
    }
}

const RERAISE_SOURCE: &str = r#"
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
"#;

#[test]
fn re_raise_from_arm_propagates() {
    for (mode, res) in both_modes("reraise", RERAISE_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] an unhandled re-raise must fail: {stdout}\n{stderr}");
        assert!(stderr.contains("Process failed with 1 errors"), "[{mode}] the re-raise must be counted once: {stderr}");
        assert!(
            stderr.contains("reraised: original"),
            "[{mode}] the re-raise must carry the original payload: {stderr}"
        );
    }
}

const LEAK_SOURCE_HEAD: &str = r#"
i: caught = 0;
i: k = 0;
fiber leaker() {
    halt.error >! "payload-" + s(k);
on halt.error as e;
    yield 1;
end
}

while (k < 2000) do
    for v in leaker() do
        caught = caught + v;
    end
    k = k + 1;
end
>! "caught=" + s(caught);
"#;

/// Refcount/unwind leak probe: 2000 halt+recover cycles with a distinct
/// string payload each. Under the 150 MB watchdog ceiling a per-iteration
/// leak breaches it hard; recovery keeps the footprint flat.
#[test]
fn unwind_path_stays_inside_ram_ceiling() {
    let (code, stdout, stderr) =
        run_mode("leak", LEAK_SOURCE_HEAD, false, &[("XCX_MAX_RAM_MB", "150")]);
    assert_eq!(code, 0, "recovery loop must complete under the RAM ceiling: {stdout}\n{stderr}");
    assert!(
        stdout.contains("caught=2000"),
        "every iteration must be recovered exactly once: {stdout}"
    );
}

const BUILTIN_R303_SOURCE: &str = r#"
func grab(i: i -> i) {
    array:i: a {10, 20, 30}
    i: idx = i + 98;
    return a.get(idx);
}

fiber w(i: k) {
    yield grab(k);
on halt.error as e;
    >! "payload: " + e;
    yield 404;
end
}

i: sum = 0;
i: k = 0;
while (k < 60) do
    for v in w(k) do
        sum = sum + v;
    end
    k = k + 1;
end
>! s(sum);
"#;

/// Option (b) parity: a builtin R-series failure (array index out of
/// bounds) raised inside a WARM JIT callee must be caught by the fiber's
/// recovery arm in BOTH backends, with the real R-message as the bound
/// payload, and the recovery must undo the error tally (clean exit).
#[test]
fn builtin_r303_is_catchable_with_real_payload() {
    for (mode, res) in both_modes("b_r303", BUILTIN_R303_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] recovered builtin halts must not fail the process: {stdout}\n{stderr}");
        assert!(
            stdout.contains("payload: R303: Array index out of bounds: 98 (Array length: 3)"),
            "[{mode}] the arm must bind the real R-message: {stdout}"
        );
        assert_eq!(stdout.matches("payload: R303").count(), 60, "[{mode}] every iteration must be caught: {stdout}");
        assert!(stdout.contains("24240"), "[{mode}] the arm's yield must feed the loop: {stdout}");
        assert!(
            !stderr.contains("Process failed"),
            "[{mode}] a fully recovered run must not report process errors: {stderr}"
        );
    }
}

const BUILTIN_DIVZERO_SOURCE: &str = r#"
func divide(i: i -> i) {
    return 100 / i;
}

fiber w(i: k) {
    yield divide(k);
on halt.error as e;
    >! "caught div: " + e;
    yield -1;
end
}

i: sum = 0;
i: k = 0;
while (k < 60) do
    for v in w(k) do
        sum = sum + v;
    end
    k = k + 1;
end
>! s(sum);
"#;

/// Div-by-zero is a halting runtime error in both backends: the arm
/// catches it (payload bound), the tally is undone, and the sum proves
/// the arm's replacement value reached the loop.
#[test]
fn builtin_div_zero_is_catchable_with_real_payload() {
    for (mode, res) in both_modes("b_div0", BUILTIN_DIVZERO_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] recovered division by zero must not fail the process: {stdout}\n{stderr}");
        assert!(
            stdout.contains("caught div: ERROR halt: division by zero"),
            "[{mode}] the arm must bind the division message: {stdout}"
        );
        assert!(stdout.contains("440"), "[{mode}] the arm's replacement value must reach the loop: {stdout}");
        assert!(
            !stderr.contains("Process failed"),
            "[{mode}] a fully recovered run must not report process errors: {stderr}"
        );
    }
}

const BUILTIN_TALLY_ACROSS_SUSPEND_SOURCE: &str = r#"
func grab(i: i -> i) {
    array:i: a {1}
    return a.get(i);
}

fiber w(i: k) {
    yield grab(k);
on halt.error as e;
    yield 404;
end
}

i: sum = 0;
i: j = 0;
while (j < 60) do
    for v in w(9) do
        sum = sum + v;
    end
    j = j + 1;
end
>! s(sum);
"#;

/// The recovery arm yields BEFORE its terminating recover — the pending
/// halt state must survive the fiber suspension (stashed with the fiber,
/// not observable by outer frames) so the tally is undone exactly once
/// per catch and the process stays clean.
#[test]
fn builtin_halt_tally_survives_fiber_suspension() {
    for (mode, res) in both_modes("b_tally", BUILTIN_TALLY_ACROSS_SUSPEND_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] must exit cleanly: {stdout}\n{stderr}");
        assert!(stdout.contains("24240"), "[{mode}] every iteration must be caught exactly once (60 x 404): {stdout}");
        assert!(
            !stderr.contains("Process failed"),
            "[{mode}] the tally must be undone across suspension: {stderr}"
        );
    }
}

const BUILTIN_UNCAUGHT_SOURCE: &str = r#"
array:i: g {1, 2, 3}
>! s(g.get(99));
"#;

/// An UNCAUGHT builtin halt keeps the legacy tally behavior: the R-message
/// prints, the process fails with the error count, exit code 1 — in both
/// backends.
#[test]
fn uncaught_builtin_halt_fails_the_process_identically() {
    for (mode, res) in both_modes("b_uncaught", BUILTIN_UNCAUGHT_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] an uncaught builtin halt must fail the process: {stdout}\n{stderr}");
        assert!(
            stderr.contains("R303: Array index out of bounds: 99 (Array length: 3)"),
            "[{mode}] the R-message must be printed: {stderr}"
        );
        assert!(
            stderr.contains("Process failed with 1 errors"),
            "[{mode}] the tally must survive (uncaught, never recovered): {stderr}"
        );
    }
}

// ---------------------------------------------------------------------------
// Full interpreter/JIT parity battery: every scenario below must behave
// IDENTICALLY in JIT and --no-jit modes — output, exit code, and tally.
// ---------------------------------------------------------------------------

const PARITY_UNCAUGHT_MAIN_SOURCE: &str = r#"
array:i: g {1, 2, 3}
i: v = g.get(99);
>! "AFTER";
"#;

/// An uncaught builtin halt raised in MAIN's own frame terminates the
/// script immediately in both backends — post-halt statements never run.
#[test]
fn parity_uncaught_error_in_main_stops_without_post_halt_code() {
    for (mode, res) in both_modes("p_umain", PARITY_UNCAUGHT_MAIN_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] uncaught failure must exit 1: {stdout}\n{stderr}");
        assert!(
            stderr.contains("R303: Array index out of bounds: 99 (Array length: 3)"),
            "[{mode}] the R-line must carry the same span context in both backends: {stderr}"
        );
        assert!(
            stderr.contains("Process failed with 1 errors"),
            "[{mode}] the tally must survive: {stderr}"
        );
        assert!(
            !stdout.contains("AFTER"),
            "[{mode}] post-halt statements must not run: {stdout}"
        );
    }
}

const PARITY_UNCAUGHT_CALLEE_SOURCE: &str = r#"
array:i: nums {10, 20, 30}
func try_oob(-> b) {
    i: val = nums.get(5);
    return false;
}
i: v = nums.get(0);
if (v == 10) then
    >! "get0-ok";
end
try_oob();
>! "still alive";
"#;

#[test]
fn parity_uncaught_callee_error_stops_top_level() {
    for (mode, res) in both_modes("p_callee", PARITY_UNCAUGHT_CALLEE_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] the kept tally must fail the process: {stdout}\n{stderr}");
        assert!(!stdout.contains("still alive"), "[{mode}] the caller must stop after an unhandled callee halt: {stdout}");
        assert!(stdout.contains("get0-ok"), "[{mode}] the valid operation before the failure must succeed: {stdout}");
        assert!(stderr.contains("Process failed with 1 errors"), "[{mode}] tally accounting must match: {stderr}");
    }
}

const PARITY_RERAISE_STOPS_SOURCE: &str = r#"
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
>! "AFTER";
"#;

#[test]
fn parity_reraise_stops_main_identically() {
    for (mode, res) in both_modes("p_reraise", PARITY_RERAISE_STOPS_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] an unhandled re-raise must fail the process: {stdout}\n{stderr}");
        assert!(stderr.contains("Process failed with 1 errors"), "[{mode}] the re-raise must be counted once: {stderr}");
        assert!(stderr.contains("XCX Error: original"), "[{mode}] original message missing: {stderr}");
        assert!(stderr.contains("XCX Error: reraised: original"), "[{mode}] re-raise payload missing: {stderr}");
        assert!(!stdout.contains("AFTER"), "[{mode}] post-halt statements must not run: {stdout}");
    }
}

const PARITY_FATAL_CALLEE_SOURCE: &str = r#"
func die() {
    halt.fatal >! "fatal callee";
}
>! "pre";
die();
>! "AFTER";
"#;

/// An uncaught halt.fatal in a callee is NEVER absorbed at the top level:
/// it terminates the process through the boundary in both backends, and
/// post-halt statements do not run.
#[test]
fn parity_uncaught_fatal_in_callee_terminates() {
    for (mode, res) in both_modes("p_fcallee", PARITY_FATAL_CALLEE_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] a fatal must terminate the process: {stdout}\n{stderr}");
        assert!(stdout.contains("pre"), "[{mode}] pre-fatal statements must have run: {stdout}");
        assert!(stderr.contains("XCX Fatal: fatal callee"), "[{mode}] the fatal message must surface: {stderr}");
        assert!(!stdout.contains("AFTER"), "[{mode}] post-fatal statements must not run: {stdout}");
    }
}

const PARITY_FATAL_MAIN_SOURCE: &str = r#"
halt.fatal >! "fatal in main";
>! "AFTER";
"#;

/// A halt.fatal raised directly in main terminates immediately.
#[test]
fn parity_fatal_in_main_terminates_immediately() {
    for (mode, res) in both_modes("p_fmain", PARITY_FATAL_MAIN_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] a fatal must terminate the process: {stdout}\n{stderr}");
        assert!(stderr.contains("XCX Fatal: fatal in main"), "[{mode}] the fatal message must surface: {stderr}");
        assert!(!stdout.contains("AFTER"), "[{mode}] post-fatal statements must not run: {stdout}");
    }
}

const PARITY_RECURSION_CAUGHT_SOURCE: &str = r#"
func deep(i: n -> i) {
    return deep(i + 1);
}
fiber f() {
    yield deep(0);
on halt.error as e;
    if (e HAS "Recursion limit") then
        >! "recursion caught";
    end
    yield 7;
end
}
for v in f() do
    if (v != false) then
        >! s(v);
    end
end
"#;

/// The recursion limit is a catchable halt.error in both backends — even
/// when the runaway recursion happens inside warm JIT code.
#[test]
fn parity_recursion_limit_is_catchable() {
    for (mode, res) in both_modes("p_rec", PARITY_RECURSION_CAUGHT_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] a caught recursion limit must not fail the process: {stdout}\n{stderr}");
        assert!(stdout.contains("recursion caught"), "[{mode}] the arm must catch the recursion halt: {stdout}");
        assert!(stdout.contains("7"), "[{mode}] the arm's yield must reach the loop: {stdout}");
        assert!(!stderr.contains("Process failed"), "[{mode}] the tally must be undone: {stderr}");
    }
}

const PARITY_SLICE_CAUGHT_SOURCE: &str = r#"
func cut(s: s -> s) {
    return s.slice(0, 99);
}
fiber w() {
    yield cut("abc");
on halt.error as e;
    >! "slice: " + e;
    yield 0;
end
}
i: k = 0;
while (k < 60) do
    for v in w() do
        k = k + 0;
    end
    k = k + 1;
end
"#;

/// String.slice out of bounds raises R303 with the same message text in
/// both backends — catchable through warm JIT code with identical payload.
#[test]
fn parity_string_slice_oob_is_catchable() {
    for (mode, res) in both_modes("p_slice", PARITY_SLICE_CAUGHT_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] must exit cleanly: {stdout}\n{stderr}");
        let count = stdout.matches("slice: R303: String.slice out of bounds").count();
        assert!(count >= 59, "[{mode}] the arm must catch the slice raise with the real message (got {count}): {stdout}");
        assert!(!stderr.contains("Process failed"), "[{mode}] tally must be undone: {stderr}");
    }
}

const PARITY_MAP_MISSING_CAUGHT_SOURCE: &str = r#"
map: ages {
    schema = [s <-> i]
    data = [EMPTY]
}
ages.insert("alice", 30);
fiber w() {
    yield ages.get("bob");
on halt.error as e;
    >! "map: " + e;
    yield -1;
end
}
i: sum = 0;
i: k = 0;
while (k < 60) do
    for v in w() do
        sum = sum + v;
    end
    k = k + 1;
end
>! s(sum);
"#;

/// A missing map key is a catchable halt.error whose payload is the same
/// "Map key not found in .get()" message in both backends.
#[test]
fn parity_map_missing_key_is_catchable() {
    for (mode, res) in both_modes("p_map", PARITY_MAP_MISSING_CAUGHT_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 0, "[{mode}] must exit cleanly: {stdout}\n{stderr}");
        assert!(stdout.contains("map: Map key not found in .get()"), "[{mode}] payload mismatch: {stdout}");
        assert!(stdout.contains("-60"), "[{mode}] the arm's replacement value must reach the loop: {stdout}");
        assert!(!stderr.contains("Process failed"), "[{mode}] tally must be undone: {stderr}");
    }
}

const PARITY_MIXED_TALLY_SOURCE: &str = r#"
func fail(i: i -> i) {
    array:i: a {1}
    return a.get(i);
}
fiber w(i: k) {
    yield fail(k);
on halt.error;
    yield 0;
end
}
i: j = 0;
while (j < 60) do
    for v in w(9) do
        j = j + 0;
    end
    j = j + 1;
end
>! "caught=" + s(j);
func uncaught(-> i) {
    array:i: b {1}
    return b.get(5);
}
uncaught();
>! "still here";
"#;

#[test]
fn parity_mixed_caught_then_uncaught_tally() {
    for (mode, res) in both_modes("p_mixed", PARITY_MIXED_TALLY_SOURCE).into_iter().enumerate() {
        let (code, stdout, stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert_eq!(code, 1, "[{mode}] the uncaught halt must fail the process: {stdout}\n{stderr}");
        assert!(stdout.contains("caught=60"), "[{mode}] all recovery iterations must finish: {stdout}");
        assert!(!stdout.contains("still here"), "[{mode}] the caller must stop after the unhandled callee halt: {stdout}");
        assert!(stderr.contains("Process failed with 1 errors"), "[{mode}] exactly one error must be tallied: {stderr}");
    }
}

const PARITY_PAYLOAD_EXACT_SOURCE: &str = r#"
func boom() {
    halt.error >! "code: 42 - ok";
}
fiber w() {
    boom();
on halt.error as e;
    if (e == "code: 42 - ok") then
        yield "payload-equal";
    else
        yield "payload-mismatch";
    end
end
}
for v in w() do
    if (v != false) then
        >! v;
    end
end
"#;

/// The payload binding is the exact string form of the `>!` expression.
#[test]
fn parity_payload_binding_is_exact() {
    for (mode, res) in both_modes("p_pay", PARITY_PAYLOAD_EXACT_SOURCE).into_iter().enumerate() {
        let (_code, stdout, _stderr) = res;
        let mode = if mode == 0 { "jit" } else { "no-jit" };
        assert!(stdout.contains("payload-equal"), "[{mode}] the bound payload must equal the halt message exactly: {stdout}");
        assert!(!stdout.contains("payload-mismatch"), "[{mode}] payload comparison must not fail: {stdout}");
    }
}
