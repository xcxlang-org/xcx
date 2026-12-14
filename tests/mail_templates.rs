#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MODES: &[&[&str]] = &[
    &[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"],
];

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(fixture: &str, flags: &[&str], environment: &[(&str, &str)]) -> (i32, String, String) {
    let directory = ArtifactDirectory::new("mail_templates");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail").join(fixture);
    let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags).arg(fixture).envs(environment.iter().copied()).current_dir(&directory)
        .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
        .spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = process.0.try_wait().unwrap() { break status; }
        assert!(Instant::now() < deadline, "mail fixture timed out: {flags:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', "");
    let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
    directory.complete();
    (status.code().unwrap(), stdout, stderr)
}

#[test]
fn templates_match_in_main_hot_functions_and_fibers_in_every_mode() {
    let expected = concat!(
        "ESCAPE=&amp;&lt;&gt;&quot;&#39;\n",
        "HTML=<p>Alice &amp; Bob</p>[&lt;Book&gt;:2]\n",
        "TEXT=Alice & Bob\n",
        "RAW=Alice & Bob\n",
        "SCALARS=null;true;7;&lt;&amp;;\n",
        "HOT=Alice &amp; Bob|Alice & Bob|&lt;\n",
        "FIBER=Alice &amp; Bob\nCOMPLETE\n",
    );
    for flags in MODES {
        let (code, stdout, stderr) = run("template_operations.xcx", flags, &[]);
        assert_eq!(code, 0, "{flags:?}: {stdout}\n{stderr}");
        assert_eq!(stdout, expected, "{flags:?}");
        assert!(stderr.is_empty(), "{flags:?}: {stderr}");
    }
}

#[test]
fn module_calls_survive_include_aliases_and_mail_remains_an_ordinary_identifier() {
    for flags in MODES {
        for (fixture, expected) in [
            ("template_include.xcx", "Hello &lt;Alice&gt;\n"),
            ("template_identifier.xcx", "ordinary\nordinary\n"),
        ] {
            let (code, stdout, stderr) = run(fixture, flags, &[]);
            assert_eq!(code, 0, "{fixture} {flags:?}: {stdout}\n{stderr}");
            assert_eq!(stdout, expected, "{fixture} {flags:?}");
            assert!(stderr.is_empty(), "{fixture} {flags:?}: {stderr}");
        }
    }
}

#[test]
fn errors_abort_uncaught_frames_and_recovery_can_render_again() {
    for flags in MODES {
        let (code, stdout, stderr) = run("template_abort.xcx", flags, &[]);
        assert_eq!(code, 1, "{flags:?}: {stdout}\n{stderr}");
        assert!(!stdout.contains("UNREACHABLE"), "{flags:?}: {stdout}");
        assert!(stderr.contains("R607:"), "{flags:?}: {stderr}");
        let (code, stdout, stderr) = run("template_recovery.xcx", flags, &[]);
        assert_eq!(code, 0, "{flags:?}: {stdout}\n{stderr}");
        assert!(stdout.contains("CAUGHT=R607:"), "{flags:?}: {stdout}");
        assert!(stdout.contains("REUSED=Alice\nCOMPLETE\n"), "{flags:?}: {stdout}");
        assert!(!stdout.contains("UNREACHABLE"), "{flags:?}: {stdout}");
        assert!(stderr.contains("R607:"), "{flags:?}: {stderr}");
    }
}

#[test]
fn malformed_paths_loops_and_limits_recover_after_hot_function_calls() {
    let excessive = serde_json::json!({"items":vec![0; 1001]}).to_string();
    let cases = [
        ("{{missing}}", r#"{"name":"Alice"}"#),
        ("{{name}", r#"{"name":"Alice"}"#),
        ("{{items}}", r#"{"items":[]}"#),
        ("{{#each items}}{{outside}}{{/each}}", r#"{"outside":"root","items":[1]}"#),
        ("{{#each items}}{{#each items}}{{/each}}{{/each}}", r#"{"items":[]}"#),
        ("{{#each items}}{{/each}}", excessive.as_str()),
    ];
    for flags in MODES {
        for (source, data) in cases {
            let (code, stdout, stderr) = run("template_runtime_errors.xcx", flags, &[
                ("XCX_MAIL_TEST_TEMPLATE", source), ("XCX_MAIL_TEST_DATA", data),
            ]);
            assert_eq!(code, 0, "{source} {flags:?}: {stdout}\n{stderr}");
            assert!(stdout.contains("CAUGHT=R607:"), "{source} {flags:?}: {stdout}");
            assert!(stdout.contains("REUSED=ready\nCOMPLETE\n"), "{source} {flags:?}: {stdout}");
            assert!(!stdout.contains("UNREACHABLE"), "{source} {flags:?}: {stdout}");
            assert!(stderr.contains("R607:"), "{source} {flags:?}: {stderr}");
        }
    }
}

#[test]
fn semantic_signatures_and_function_yield_rules_are_enforced() {
    for flags in MODES {
        for (fixture, diagnostic) in [
            ("template_argument_type.xcx", "[S103]"),
            ("template_argument_count.xcx", "[S111]"),
            ("template_yield_in_function.xcx", "[S208]"),
        ] {
            let (code, stdout, stderr) = run(fixture, flags, &[]);
            assert_ne!(code, 0, "{fixture} {flags:?}: {stdout}\n{stderr}");
            assert!(stdout.contains(diagnostic) || stderr.contains(diagnostic), "{fixture} {flags:?}: {stdout}\n{stderr}");
        }
    }
}
