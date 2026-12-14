//! Differential parity harness: runs every corpus program in BOTH
//! execution modes (JIT and `--no-jit`) and fails when their observable
//! behavior diverges — stdout, stderr or exit code.
//!
//! This is the active bug-hunting gate for the "same language, two
//! backends" contract. Unlike the spec-scenario runner (which evaluates
//! a fixture's own assertions in one mode), this harness compares the
//! two backends against each other, so any interpreter/JIT divergence
//! in a covered program is a test failure regardless of whether the
//! program self-checks.
//!
//! Covered corpora:
//! - `programs/*.xcx` (module support files without a standalone entry
//!   point are excluded)
//! - `tests/cli_tests/**/*.xcx` under the same metadata conventions as
//!   `spec_scenarios.rs`
//!
//! Skipped: HTTP server scenarios (they bind ports and never terminate),
//! compile-error fixtures (frontend-only, no backend divergence
//! surface), and `programs/45_random_perf.xcx` (prints random draws and
//! timings — its output is nondeterministic by design; its assertions
//! still run under `spec_scenarios`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT_SECS: u64 = 60;

/// Programs whose stdout is nondeterministic by design (random draws,
/// timing measurements printed verbatim). Their parity is covered by
/// their own assertions under `spec_scenarios`.
const NONDETERMINISTIC_OUTPUT: &[&str] = &["programs/45_random_perf.xcx"];

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn collect_xcx_files(root: &Path, out: &mut Vec<PathBuf>) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().map(|e| e == "xcx").unwrap_or(false) {
                out.push(path);
            }
        }
    }
}

fn parse_meta(path: &Path) -> (bool, bool) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut expect_compile_error = text.contains("Runner: expect_compile_error")
        || text.contains("SHOULD NOT compile");
    // Server scenario detection mirrors spec_scenarios.rs.
    let is_server_test = text
        .lines()
        .any(|l| l.starts_with("serve") && l[5..].trim_start().starts_with(':'));
    if text.contains("halt.fatal")
        && text.contains("SHOULD NOT execute")
        && !expect_compile_error
    {
        expect_compile_error = false;
    }
    (expect_compile_error, is_server_test)
}

fn run_file(xcx_bin: &Path, path: &Path, root_tmp: &Path, no_jit: bool) -> Result<Run, String> {
    // Each run gets its own fresh work directory: fixtures that write
    // files (databases, stores) must never observe state left by a
    // previous run, or the differ would compare different workloads.
    let tag = format!(
        "{}_{}_{}",
        std::process::id(),
        path.file_stem().unwrap().to_string_lossy(),
        if no_jit { "nojit" } else { "jit" }
    );
    let work_dir = root_tmp.join(tag);
    std::fs::create_dir_all(work_dir.join("tests_tmp")).map_err(|e| e.to_string())?;

    let mut cmd = Command::new(xcx_bin);
    cmd.arg(path)
        .current_dir(&work_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if no_jit {
        cmd.arg("--no-jit");
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(TIMEOUT_SECS);
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                let mut stderr = String::new();
                if let Some(mut out) = child.stdout.take() {
                    use std::io::Read;
                    let _ = out.read_to_string(&mut stdout);
                }
                if let Some(mut err) = child.stderr.take() {
                    use std::io::Read;
                    let _ = err.read_to_string(&mut stderr);
                }
                break Ok(Run {
                    code: status.code(),
                    stdout,
                    stderr,
                });
            }
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    break Err("timeout".to_string());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => break Err(e.to_string()),
        }
    };
    std::fs::remove_dir_all(&work_dir).ok();
    result
}

/// Mandatory gate: every corpus program must produce byte-identical
/// stdout, stderr, and exit code in both backends. The first sweep found
/// 19 divergences (triaged in `bugs/2026-09-26_differential_findings.md`);
/// all are fixed, and any future divergence fails the suite.
#[test]
fn differential_parity_jit_vs_interpreter() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let xcx_bin = PathBuf::from(env!("CARGO_BIN_EXE_xcx"));

    let mut fixtures: Vec<PathBuf> = Vec::new();
    let mut skipped_servers = 0usize;
    let programs = root.join("programs");
    let mut programs_files = Vec::new();
    collect_xcx_files(&programs, &mut programs_files);
    for p in programs_files {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if name.starts_with("46_") {
            continue;
        }
        // Server programs (`serve:`) never exit and cannot be diffed
        // between backends — same exclusion as the scenario fixtures.
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        if text
            .lines()
            .any(|l| l.starts_with("serve") && l[5..].trim_start().starts_with(':'))
        {
            skipped_servers += 1;
            continue;
        }
        let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if NONDETERMINISTIC_OUTPUT.contains(&rel.as_str()) {
            continue;
        }
        fixtures.push(p);
    }
    let scenarios = root.join("tests").join("cli_tests");
    let mut scenario_files = Vec::new();
    collect_xcx_files(&scenarios, &mut scenario_files);
    for p in scenario_files {
        let (expect_compile_error, is_server_test) = parse_meta(&p);
        if expect_compile_error || is_server_test {
            continue;
        }
        fixtures.push(p);
    }
    fixtures.sort();
    assert!(
        fixtures.len() > 100,
        "differential harness found too few fixtures — discovery broken"
    );

    let root_tmp = std::env::temp_dir().join(format!("xcx_diff_run_{}", std::process::id()));
    std::fs::create_dir_all(&root_tmp).expect("create diff tmp root");

    use std::io::Write;
    let mut err = std::io::stderr();
    let _ = writeln!(err, "=========== DIFFERENTIAL PARITY (JIT vs --no-jit) ===========");
    let _ = writeln!(err, "Server programs excluded from this terminating-process comparison: {skipped_servers}");

    let mut checked = 0usize;
    let mut divergences: Vec<String> = Vec::new();

    for path in &fixtures {
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let jit = match run_file(&xcx_bin, path, &root_tmp, false) {
            Ok(r) => r,
            Err(e) => {
                divergences.push(format!("{rel}: JIT run error: {e}"));
                continue;
            }
        };
        let nojit = match run_file(&xcx_bin, path, &root_tmp, true) {
            Ok(r) => r,
            Err(e) => {
                divergences.push(format!("{rel}: --no-jit run error: {e}"));
                continue;
            }
        };
        checked += 1;

        let mut diffs: Vec<&str> = Vec::new();
        if jit.code != nojit.code {
            diffs.push("exit-code");
        }
        if jit.stdout != nojit.stdout {
            diffs.push("stdout");
        }
        if jit.stderr != nojit.stderr {
            diffs.push("stderr");
        }
        if !diffs.is_empty() {
            let mut detail = String::new();
            if jit.stdout != nojit.stdout {
                detail.push_str(&stream_diff("stdout", &jit.stdout, &nojit.stdout));
            }
            if jit.stderr != nojit.stderr {
                detail.push_str(&stream_diff("stderr", &jit.stderr, &nojit.stderr));
            }
            divergences.push(format!(
                "{rel}: DIVERGENCE [{}] (exit jit={:?} nojit={:?})\n{}",
                diffs.join(", "),
                jit.code,
                nojit.code,
                detail
            ));
        }
    }

    let _ = writeln!(err, "  DIFFERENTIAL SUMMARY: {checked} programs compared in both modes");
    let _ = std::fs::remove_dir_all(&root_tmp);

    assert!(
        divergences.is_empty(),
        "interpreter/JIT divergences found:\n{}",
        divergences.join("\n")
    );
}

/// Line-pair diff without external crates: walks both streams in lockstep
/// and prints every mismatching line pair (index, jit, nojit), then any
/// surplus lines of the longer stream. Capped to keep failure output sane.
fn stream_diff(name: &str, jit: &str, nojit: &str) -> String {
    let mut out = format!("  --- {name} diff (jit | no-jit) ---\n");
    let a: Vec<&str> = jit.lines().collect();
    let b: Vec<&str> = nojit.lines().collect();
    let mut shown = 0;
    for i in 0..a.len().max(b.len()) {
        let la = a.get(i).copied().unwrap_or("<absent>");
        let lb = b.get(i).copied().unwrap_or("<absent>");
        if la != lb {
            out.push_str(&format!("    line {}: jit: {la:?}\n    line {}: no-jit: {lb:?}\n", i + 1, i + 1));
            shown += 1;
            if shown >= 10 {
                out.push_str("    … (truncated)\n");
                break;
            }
        }
    }
    if shown == 0 {
        // Identical lines but different streams: whitespace/line-ending only.
        out.push_str(&format!("    jit: {jit:?}\n    no-jit: {nojit:?}\n"));
    }
    out
}
