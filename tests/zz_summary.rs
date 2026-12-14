//! Runs last (the target name sorts after every other suite) and prints the
//! total regression-test count across the workspace, so `cargo test` ends
//! with one aggregate number instead of per-binary summaries only.
//!
//! The count has two parts:
//! - a static inventory of `#[test]` functions in `src/` and `tests/`,
//!   minus the dynamic fixture-runner wrappers (their work is counted as
//!   the fixtures themselves, not as one opaque test each),
//! - the `.xcx` scenario fixtures under `tests/cli_tests/**` — every
//!   fixture is one executed test case (the stability suite and the spec
//!   scenario suite are two verdict engines over the same corpus, so the
//!   corpus is counted once). Server scenarios without clients are reported separately.

use std::path::PathBuf;

#[path = "common/scenario_metadata.rs"]
pub mod scenario_metadata;

/// Dynamic fixture-runner entry points: each executes the
/// `tests/cli_tests/**` corpus and is therefore represented in the total
/// by the fixture count, never by its own single `#[test]`.
const DYNAMIC_RUNNER_FNS: [&str; 2] = ["fn spec_scenarios_suite(", "fn run_xcx_stability_suite("];

#[test]
fn total_test_summary() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<(String, usize)> = Vec::new();
    let mut stack = vec![root.join("src"), root.join("tests")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read directory").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().map(|e| e == "rs").unwrap_or(false) {
                let content = std::fs::read_to_string(&path).unwrap_or_default();
                // count attribute LINES only ("#[test]" at line start) so this
                // file's own doc comment and match-string do not self-count
                let mut n = content
                    .lines()
                    .filter(|l| l.trim_start().starts_with("#[test]"))
                    .count();
                // dynamic runners are represented by their fixtures
                for runner in DYNAMIC_RUNNER_FNS {
                    if content.contains(runner) {
                        n = n.saturating_sub(1);
                    }
                }
                if n > 0 {
                    let rel = path
                        .strip_prefix(&root)
                        .unwrap_or(&path)
                        .display()
                        .to_string()
                        .replace('\\', "/");
                    files.push((rel, n));
                }
            }
        }
    }
    files.sort();

    let scenario_dir = root.join("tests").join("cli_tests");
    let mut scenarios = 0usize;
    let mut server_skipped = 0usize;
    let mut scenario_stack = vec![scenario_dir.clone()];
    while let Some(dir) = scenario_stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read scenario dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                scenario_stack.push(path);
            } else if path.extension().map(|e| e == "xcx").unwrap_or(false) {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                if scenario_metadata::Meta::parse(&text).skips_server() {
                    server_skipped += 1;
                } else {
                    scenarios += 1;
                }
            }
        }
    }

    let static_total: usize = files.iter().map(|(_, n)| n).sum();
    let total = static_total + scenarios;
    // libtest captures print!-macro output; a direct write to the process
    // stderr bypasses that capture, so the summary stays visible at the end
    // of a plain `cargo test` run.
    use std::io::Write;
    let mut err = std::io::stderr();
    let _ = writeln!(err, "================ REGRESSION SUMMARY ================");
    for (file, n) in &files {
        let _ = writeln!(err, "  {n:4}  {file}");
    }
    if scenarios > 0 || server_skipped > 0 {
        let _ = writeln!(
            err,
            "  {scenarios:4}  tests/cli_tests/** scenarios ({} server scenario(s) skipped, not counted)",
            server_skipped
        );
    }
    let _ = writeln!(
        err,
        "  TOTAL: {total} tests in {} files — every suite above must report 0 failed",
        files.len()
    );
    let _ = err.flush();
    assert!(total > 0, "test inventory came up empty");
}
