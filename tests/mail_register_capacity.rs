#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fmt::Write;
use std::fs::File;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Run {
    directory: ArtifactDirectory,
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(source: &str, flags: &[&str]) -> Run {
    let directory = ArtifactDirectory::new("mail_register_capacity");
    let input = directory.join("program.xcx");
    std::fs::write(&input, source).unwrap();
    let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx")).args(flags).arg(input)
        .current_dir(&directory)
        .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
        .spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = process.0.try_wait().unwrap() { break status; }
        assert!(Instant::now() < deadline, "capacity test timed out: {flags:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    Run {
        code: status.code().unwrap(),
        stdout: std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', ""),
        stderr: std::fs::read_to_string(directory.join("stderr.log")).unwrap(),
        directory,
    }
}

fn declaration_source(locals: usize, domains: usize, nested: bool, sender: &str) -> String {
    let mut function = String::from("func configure_boundary(-> mail) {\n");
    for index in 0..locals { writeln!(function, "i: local_{index} = {index};").unwrap(); }
    writeln!(function, "mail: configured {{\nhost = \"localhost\",\nport = 587,\nfrom = {sender},\nallow = [").unwrap();
    for index in 0..domains {
        if index != 0 { function.push(','); }
        write!(function, "\"d{index}.example.com\"").unwrap();
    }
    function.push_str("],\ndry_run = true\n}\nreturn configured;\n}\n");
    if nested { function = format!("if (true) then\n{function}end\n"); }
    function.push_str("mail: observed = configure_boundary();\n>! observed.type();\n>! \"COMPLETE\";\n");
    function
}

fn assert_capacity_failure(result: &Run, flags: &[&str]) {
    assert_eq!(result.code, 1, "{flags:?}: {}\n{}", result.stdout, result.stderr);
    let diagnostics = format!("{}\n{}", result.stdout, result.stderr);
    assert_eq!(diagnostics.matches("[S119]").count(), 1, "{flags:?}: {diagnostics}");
    assert!(!diagnostics.contains("R608"), "{flags:?}: {diagnostics}");
    assert!(!diagnostics.contains("panicked"), "{flags:?}: {diagnostics}");
    assert!(!result.stdout.contains("EXECUTION_STARTED"), "{flags:?}: {}", result.stdout);
    assert!(!result.stdout.contains("COMPLETE"), "{flags:?}: {}", result.stdout);
}

#[test]
fn overflowing_mail_window_fails_before_execution_and_during_check_in_every_mode() {
    let source = include_str!("fixtures/mail/register_window_exhaustion.xcx");
    for flags in MODES {
        for check in [false, true] {
            let mut arguments = flags.to_vec();
            if check { arguments.push("--check"); }
            let result = run(source, &arguments);
            assert_capacity_failure(&result, &arguments);
            result.directory.complete();
        }
    }
}

#[test]
fn valid_mail_near_the_register_limit_works_through_ast_and_hir() {
    for nested in [false, true] {
        let source = declaration_source(243, 1, nested, "\"sender@example.com\"");
        for flags in MODES {
            let result = run(&source, flags);
            assert_eq!(result.code, 0, "{nested} {flags:?}: {}\n{}", result.stdout, result.stderr);
            assert_eq!(result.stdout, "mail\nCOMPLETE\n", "{nested} {flags:?}");
            assert!(result.stderr.is_empty(), "{nested} {flags:?}: {}", result.stderr);
            result.directory.complete();
        }
    }
}

#[test]
fn collection_scratch_exhaustion_is_checked_after_a_representable_mail_window() {
    for nested in [false, true] {
        let source = declaration_source(240, 8, nested, "\"sender@example.com\"");
        for flags in MODES {
            let result = run(&source, flags);
            assert_capacity_failure(&result, flags);
            assert!(result.stdout.contains("allow = ["), "{}\n{}", result.stdout, result.stderr);
            result.directory.complete();
        }
    }
}

#[test]
fn function_argument_scratch_exhaustion_propagates_out_of_configuration_fields() {
    for nested in [false, true] {
        let header = "func sender(s: first, s: second, s: third, s: fourth, s: fifth, s: sixth, s: seventh, s: eighth -> s) { return first; }\n";
        let source = format!("{header}{}", declaration_source(240, 1, nested,
            "sender(\"sender@example.com\", \"a\", \"b\", \"c\", \"d\", \"e\", \"f\", \"g\")"));
        for flags in MODES {
            let result = run(&source, flags);
            assert_capacity_failure(&result, flags);
            result.directory.complete();
        }
    }
}

#[test]
fn a_maximum_size_native_domain_array_remains_usable_as_configuration() {
    let mut source = String::from("array:s: domains {");
    for index in 0..256 {
        if index != 0 { source.push(','); }
        write!(source, "\"d{index}.example.com\"").unwrap();
    }
    source.push_str("}\nmail: configured { host = \"localhost\", port = 587, from = \"sender@example.com\", allow = domains, dry_run = true }\n>! configured.type();\n");
    for flags in MODES {
        let result = run(&source, flags);
        assert_eq!(result.code, 0, "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(result.stdout, "mail\n");
        assert!(result.stderr.is_empty(), "{flags:?}: {}", result.stderr);
        result.directory.complete();
    }
}
