#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs;
use std::path::Path;
use std::process::Command;

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];

fn run(directory: &ArtifactDirectory, fixture: &str, flags: &[&str], should_send: bool) -> String {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(fixture);
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg("--threshold=1").args(flags).arg(source)
        .env("XCX_TEST_SEND_MAIL", should_send.to_string())
        .current_dir(directory)
        .output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap().replace('\r', "");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success() && stderr.is_empty(), "{flags:?}: {stdout}\n{stderr}");
    stdout
}

#[test]
fn logical_operators_evaluate_only_required_operands_once_in_order() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("short_circuit_evaluation");
        let stdout = run(&directory, "runtime/short_circuit_effects.xcx", flags, false);
        assert_eq!(stdout, "false\ntrue\ntrue\nfalse\ntrue\nACEFGHIJ\n", "{flags:?}");
        directory.complete();
    }
}

#[test]
fn guarded_mail_sends_only_publish_when_the_right_operand_is_required() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("short_circuit_mail");
        let stdout = run(&directory, "mail/send_short_circuit.xcx", flags, false);
        assert_eq!(stdout, "false\ntrue\n", "{flags:?}");
        let outbox = directory.join("mail_outbox");
        assert!(!outbox.exists(), "{flags:?}: skipped sends created an outbox");

        let stdout = run(&directory, "mail/send_short_circuit.xcx", flags, true);
        assert_eq!(stdout, "true\ntrue\n", "{flags:?}");
        let messages: Vec<_> = fs::read_dir(outbox).unwrap().map(|entry| {
            let path = entry.unwrap().path();
            assert_eq!(path.extension().and_then(|extension| extension.to_str()), Some("eml"));
            fs::read_to_string(path).unwrap()
        }).collect();
        assert_eq!(messages.len(), 2, "{flags:?}");
        for subject in ["Enabled delivery", "Needed delivery"] {
            let header = format!("Subject: {subject}\r\n");
            assert_eq!(messages.iter().filter(|message| message.contains(&header)).count(), 1, "{flags:?}");
        }
        directory.complete();
    }
}
