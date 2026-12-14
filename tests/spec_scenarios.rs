use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "xcx_runner/fixture_process.rs"]
mod fixture_process;
#[path = "common/http_server_fixture.rs"]
mod http_server_fixture;
#[path = "common/scenario_metadata.rs"]
pub mod scenario_metadata;

use fixture_process::{FixtureOutput as Run, FixtureProcess, xcx};
use scenario_metadata::{Expected, Meta};

const TIMEOUT_SECS: u64 = 30;

struct WorkDirectory(PathBuf);

impl WorkDirectory {
    fn new() -> io::Result<Self> {
        let root = std::env::temp_dir();
        loop {
            let name = format!("xcx-scenarios-{:032x}", rand::random::<u128>());
            let path = root.join(name);
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for WorkDirectory {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("Could not remove scenario directory {}: {error}", self.0.display());
        }
    }
}

fn run_file(xcx_bin: &Path, path: &Path, work_dir: &Path, meta: &Meta) -> io::Result<Run> {
    let mut command = Command::new(xcx_bin);
    if matches!(meta.expected, Expected::CompileError) {
        command.arg("--check");
    }
    if meta.disable_jit {
        command.arg("--no-jit");
    }
    let mut child = command.arg(path)
        .current_dir(work_dir)
        .env_remove("XCX_IN_TEST_HARNESS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut out_pipe = child.stdout.take().expect("stdout pipe");
    let mut err_pipe = child.stderr.take().expect("stderr pipe");
    let out_t = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        out_pipe.read_to_end(&mut bytes)?;
        Ok::<_, io::Error>(String::from_utf8_lossy(&bytes).into_owned())
    });
    let err_t = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        err_pipe.read_to_end(&mut bytes)?;
        Ok::<_, io::Error>(String::from_utf8_lossy(&bytes).into_owned())
    });

    let deadline = Instant::now() + Duration::from_secs(TIMEOUT_SECS);
    let status = loop {
        match child.try_wait().expect("poll scenario child") {
            Some(status) => break status,
            None => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(io::Error::new(io::ErrorKind::TimedOut, format!("timed out after {TIMEOUT_SECS}s")));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    Ok(Run {
        status,
        stdout: out_t.join().expect("stdout reader panicked")?,
        stderr: err_t.join().expect("stderr reader panicked")?,
    })
}

fn run_http_scenario(server_path: &Path, client_path: &Path, work_dir: &Path, meta: &Meta) -> Run {
    let mut server_command = xcx(server_path);
    let mut client_command = xcx(client_path);
    if meta.disable_jit {
        server_command.arg("--no-jit");
        client_command.arg("--no-jit");
    }

    let (mut server, base) = http_server_fixture::start(server_command, work_dir);
    client_command.env("XCX_HTTP_SERVER_BASE", base);
    let run = FixtureProcess::spawn(client_command, work_dir, "client").wait();
    assert!(server.try_wait().is_none(), "HTTP server exited before the client completed: {:?}", server.streams());
    run
}

fn strip_colour_prefix(mut line: &str) -> &str {
    while let Some((code, rest)) = line.strip_prefix("\u{1b}[").and_then(|line| line.split_once('m')) {
        if !code.bytes().all(|byte| byte.is_ascii_digit() || byte == b';') {
            break;
        }
        line = rest;
    }
    line
}

fn compiler_message(line: &str) -> Option<&str> {
    let message = strip_colour_prefix(line).strip_prefix("ERROR")?;
    let message = strip_colour_prefix(message).strip_prefix(": ")?;
    Some(strip_colour_prefix(message))
}

fn verdict(run: &Run, meta: &Meta) -> Result<&'static str, String> {
    if run.stdout.lines().any(|line| line.contains("] FAIL") || line.starts_with("FAIL:") || line.starts_with("SUITE RESULT: FAIL")) {
        return Err("scenario reported a failed assertion".into());
    }
    if let Some(expected) = meta.expected_passes {
        let actual = run.stdout.lines().filter(|line| line.contains("] PASS") || line.starts_with("PASS:")).count();
        if expected != actual {
            return Err(format!("expected {expected} passing assertions, got {actual}"));
        }
    }
    if !matches!(meta.expected, Expected::Success) && meta.diagnostics.is_empty() {
        return Err("negative scenario must declare at least one expect_diagnostic".into());
    }
    for diagnostic in &meta.diagnostics {
        let found = if matches!(meta.expected, Expected::CompileError) {
            run.stdout.lines().filter_map(compiler_message).any(|message| message.starts_with(diagnostic))
        } else {
            run.stderr.lines().any(|message| message.contains(diagnostic))
        };
        if !found {
            return Err(format!("expected diagnostic {diagnostic}"));
        }
    }
    match meta.expected {
        Expected::Success if run.status.success() => Ok("PASS"),
        Expected::Success => Err("expected a successful exit".into()),
        Expected::CompileError
            if run.status.code() == Some(1) && (run.stderr.contains("[XCX] Syntax and semantic analysis failed")
                || run.stdout.lines().filter_map(compiler_message).any(|message| message.starts_with("[S119]"))) => Ok("COMPILE_ERROR"),
        Expected::CompileError => Err("expected a compiler diagnostic and exit status 1".into()),
        Expected::RuntimeError
            if run.status.code() == Some(1) && (run.stderr.contains("[XCX] Process failed with ")
                || run.stderr.contains("XCX Fatal:")) => Ok("RUNTIME_ERROR"),
        Expected::RuntimeError => Err("expected a runtime diagnostic and exit status 1".into()),
        Expected::UnhandledErrors(count) => {
            let report = format!("[XCX] Process failed with {count} errors.");
            if run.status.code() == Some(1) && run.stderr.lines().last() == Some(report.as_str()) {
                Ok("UNHANDLED_ERROR")
            } else {
                Err(format!("expected {count} unhandled runtime errors and exit status 1"))
            }
        }
    }
}

#[test]
fn spec_scenarios_suite() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let base = root.join("tests").join("cli_tests");
    let xcx_bin = PathBuf::from(env!("CARGO_BIN_EXE_xcx"));

    let mut fixtures: Vec<PathBuf> = Vec::new();
    let mut stack = vec![base.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read scenario directory") {
            let entry = entry.expect("read scenario directory entry");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().map(|e| e == "xcx").unwrap_or(false) {
                fixtures.push(path);
            }
        }
    }
    fixtures.sort();
    assert!(
        !fixtures.is_empty(),
        "no scenario fixtures found under tests/cli_tests"
    );

    let work_dir = WorkDirectory::new().expect("create scenario suite directory");
    let mut err = std::io::stderr();
    let _ = writeln!(err, "================ SPEC SCENARIOS ================");

    let mut passed = 0usize;
    let mut skipped = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for (index, path) in fixtures.iter().enumerate() {
        let source = std::fs::read_to_string(path).expect("read scenario source");
        let meta = Meta::parse(&source);
        let file = path.file_name().expect("scenario filename").to_string_lossy();
        if meta.skips_server() {
            skipped += 1;
            let _ = writeln!(err, "  SKIP   {file} (HTTP server scenario)");
            continue;
        }

        let case_dir = work_dir.0.join(index.to_string());
        std::fs::create_dir_all(case_dir.join("tests_tmp")).expect("create scenario working directory");
        let result = match &meta.http_client {
            Some(client) => Ok(run_http_scenario(path, &root.join("tests").join(client), &case_dir, &meta)),
            None => run_file(&xcx_bin, path, &case_dir, &meta),
        };
        let run = match result {
            Ok(run) => run,
            Err(error) => {
                let _ = writeln!(err, "  FAIL   {file}");
                failures.push(format!("{file}: {error}"));
                continue;
            }
        };
        match verdict(&run, &meta) {
            Ok(result) => {
                passed += 1;
                let _ = writeln!(err, "  {result:<13} {file} ({})", run.status);
            }
            Err(reason) => {
                let _ = writeln!(err, "  FAIL   {file}");
                failures.push(format!(
                    "{file}: {reason} ({})\nstdout:\n{}\nstderr:\n{}",
                    run.status, run.stdout, run.stderr
                ));
            }
        }
    }

    let failed = failures.len();
    let _ = writeln!(
        err,
        "  SPEC SUMMARY: passed={passed} failed={failed} skipped={skipped}"
    );
    assert!(failures.is_empty(), "spec scenarios failed:\n{}", failures.join("\n"));
}
