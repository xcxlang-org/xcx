#[path = "common/mod.rs"]
pub mod common;

fn assert_modes(name: &str, source: &str, expected: &str) {
    for (suffix, flags) in [
        ("jit", vec!["--no-inline", "--threshold=1"]),
        ("interpreter", vec!["--no-inline", "--no-jit"]),
    ] {
        let result = common::run_source(&format!("{name}_{suffix}"), source, &flags);
        assert!(result.ok(), "{}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).trim(), expected);
    }
}

#[test]
fn native_calls_pass_wide_argument_lists() {
    assert_modes("native_wide_args", r#"
func sum_eight(i: first, i: second, i: third, i: fourth,
               i: fifth, i: sixth, i: seventh, i: eighth -> i) {
    return first + second + third + fourth + fifth + sixth + seventh + eighth;
}
func forward(-> i) { return sum_eight(1, 2, 3, 4, 5, 6, 7, 8); }
>! forward();
"#, "36");
}

#[test]
fn native_calls_preserve_heap_arguments_and_return_ownership() {
    assert_modes("native_heap_returns", r#"
func decorate(s: left, s: right -> s) { return left + "::" + right; }
s: value = "start";
for n in 1 to 128 do
    value = decorate("seed", "tail");
end
>! value;
"#, "seed::tail");
}

#[test]
fn native_callee_ffi_preserves_caller_locals() {
    assert_modes("native_ffi_locals", r#"
func parse(s: raw -> i) { return raw.toInt(); }
func calculate(i: initial, s: raw -> i) {
    i: kept = initial + 7;
    s: prefix = "kept";
    i: parsed = parse(raw);
    return kept + parsed + prefix.length;
}
>! calculate(10, "25");
"#, "46");
}

#[test]
fn recursive_cycles_keep_the_unresolved_entry_path() {
    assert_modes("native_recursive_cycle", r#"
func left_step(i: remaining, s: text -> s) {
    if (remaining == 0) then return text; end
    return right_step(remaining - 1, text + "a");
}
func right_step(i: remaining, s: text -> s) {
    if (remaining == 0) then return text; end
    return left_step(remaining - 1, text + "b");
}
>! left_step(4, "x");
"#, "xabab");
}
