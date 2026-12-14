#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::net::TcpListener;
use std::path::Path;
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

fn run(fixture: &str, flags: &[&str], environment: &[(&str, &str)]) -> Run {
    let directory = ArtifactDirectory::new("mail_declaration_contracts");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail").join(fixture);
    let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx")).args(flags).arg(path)
        .env_remove("XCX_MAIL_ABSENT_USER").env_remove("XCX_MAIL_ABSENT_PASS")
        .envs(environment.iter().copied()).current_dir(&directory)
        .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
        .spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = process.0.try_wait().unwrap() { break status; }
        assert!(Instant::now() < deadline, "mail declaration timed out: {fixture} {flags:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', "");
    let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
    Run { directory, code: status.code().unwrap(), stdout, stderr }
}

fn configuration() -> serde_json::Value {
    serde_json::json!({
        "host":"smtp.unreachable.invalid", "port":587, "tls":"starttls",
        "user_key":"XCX_MAIL_ABSENT_USER", "pass_key":"XCX_MAIL_ABSENT_PASS",
        "from":"sender@example.com", "allow":["EXAMPLE.COM.","example.com"],
        "rate":100, "retries":0, "allow_plaintext":false, "dry_run":true,
    })
}

fn assert_success(result: &Run, expected: &str, context: impl std::fmt::Debug) {
    assert_eq!(result.code, 0, "{context:?}: {}\n{}", result.stdout, result.stderr);
    assert_eq!(result.stdout, expected, "{context:?}");
    assert!(result.stderr.is_empty(), "{context:?}: {}", result.stderr);
}

#[test]
fn scopes_captures_containers_typed_yields_and_include_aliases_match_in_all_modes() {
    for flags in MODES {
        for (fixture, expected) in [
            ("declaration_capture.xcx", "CAPTURE=2\nARRAY=true\nYIELD=true\nRETURN=true\nCOMPLETE\n"),
            ("declaration_branch_returns.xcx", "true\ntrue\nmail\nCOMPLETE\n"),
            ("declaration_evaluation_order.xcx", "FSHUAP\nmail\nCOMPLETE\n"),
            ("declaration_include_twice.xcx", "true\ntrue\nmail\nmail\nCOMPLETE\n"),
            ("declaration_contextual_name.xcx", "&lt;\nmail\ntrue\nMail\nCOMPLETE\n"),
        ] {
            let result = run(fixture, flags, &[]);
            assert_success(&result, expected, (fixture, flags));
            result.directory.complete();
        }
    }
}

#[test]
fn declarations_open_no_connection_and_do_not_require_environment_values() {
    for flags in MODES {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut fields = configuration();
        fields["host"] = "127.0.0.1".into();
        fields["port"] = listener.local_addr().unwrap().port().into();
        fields["dry_run"] = false.into();
        let fields = fields.to_string();
        let result = run("declaration_bound_config.xcx", flags, &[("XCX_MAIL_DECLARATION", &fields)]);
        assert_success(&result, "mail\nCOMPLETE\n", flags);
        assert!(matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
        assert_eq!(std::fs::read_dir(&result.directory).unwrap().count(), 2);
        result.directory.complete();
    }
}

#[test]
fn existing_credential_values_are_not_exposed_or_substituted_for_binding_names() {
    let fields = configuration().to_string();
    for flags in MODES {
        let result = run("declaration_bound_config.xcx", flags, &[
            ("XCX_MAIL_DECLARATION", &fields),
            ("XCX_MAIL_ABSENT_USER", "PRIVATE_USER_SENTINEL"),
            ("XCX_MAIL_ABSENT_PASS", "PRIVATE_PASS_SENTINEL"),
        ]);
        assert_success(&result, "mail\nCOMPLETE\n", flags);
        assert!(!result.stdout.contains("PRIVATE_"));
        assert!(!result.stderr.contains("PRIVATE_"));
        result.directory.complete();
    }
}

#[test]
fn evaluated_fields_reject_invalid_types_modes_domains_and_limits_without_leaking_input() {
    let cases = [
        ("port", serde_json::json!(0), "R608"),
        ("port", serde_json::json!(65536), "R608"),
        ("port", serde_json::json!(1.5), "R608"),
        ("port", serde_json::json!("587"), "R608"),
        ("rate", serde_json::json!(0), "R608"),
        ("retries", serde_json::json!(-1), "R608"),
        ("retries", serde_json::json!(4), "R608"),
        ("tls", serde_json::json!("PRIVATE_INVALID_TLS"), "R608"),
        ("host", serde_json::json!("100.100.100.200"), "R608"),
        ("host", serde_json::json!("::ffff:100.100.100.200"), "R608"),
        ("host", serde_json::json!("PRIVATE_HOST..invalid"), "R608"),
        ("allow", serde_json::json!([]), "R608"),
        ("allow", serde_json::json!(["*.PRIVATE_DOMAIN.invalid"]), "R608"),
        ("allow", serde_json::json!([1]), "R608"),
        ("allow", serde_json::json!({}), "R608"),
        ("allow", serde_json::json!(vec!["example.com";257]), "R603"),
        ("from", serde_json::json!("PRIVATE_SENDER\r\nBcc: injected@example.com"), "R606"),
        ("from", serde_json::json!("x".repeat(8193)), "R603"),
        ("user_key", serde_json::json!("PRIVATE_NAME=invalid"), "R608"),
        ("pass_key", serde_json::json!(""), "R608"),
        ("allow_plaintext", serde_json::json!(true), "R608"),
        ("dry_run", serde_json::json!(1), "R608"),
    ];
    for flags in MODES {
        for (field, value, code) in &cases {
            let mut fields = configuration();
            fields[*field] = value.clone();
            let fields = fields.to_string();
            let result = run("declaration_bound_config.xcx", flags, &[("XCX_MAIL_DECLARATION", &fields)]);
            assert_eq!(result.code, 1, "{field} {flags:?}: {}\n{}", result.stdout, result.stderr);
            assert!(!result.stdout.contains("COMPLETE"), "{field} {flags:?}: {}", result.stdout);
            assert!(result.stderr.contains(&format!("{code}:")), "{field} {flags:?}: {}", result.stderr);
            assert!(!result.stdout.contains("PRIVATE_"), "{field} {flags:?}");
            assert!(!result.stderr.contains("PRIVATE_"), "{field} {flags:?}");
            result.directory.complete();
        }
    }
}

#[test]
fn dynamic_dry_run_and_plaintext_modes_retain_their_credential_rules() {
    for flags in MODES {
        for (host, plaintext, dry_run, succeeds) in [
            ("localhost", false, true, true),
            ("localhost", false, false, false),
            ("127.0.0.1", true, false, true),
            ("::1", true, false, true),
            ("::ffff:127.0.0.1", true, false, true),
            ("10.1.2.3", true, false, false),
            ("64:ff9b::7f00:1", true, false, false),
            ("168.63.129.16", false, true, false),
        ] {
            let mut fields = configuration();
            fields["host"] = host.into();
            fields["allow_plaintext"] = plaintext.into();
            fields["dry_run"] = dry_run.into();
            let fields = fields.to_string();
            let result = run("declaration_unbound_config.xcx", flags, &[("XCX_MAIL_DECLARATION", &fields)]);
            if succeeds { assert_success(&result, "mail\nCOMPLETE\n", (host, flags)); }
            else {
                assert_eq!(result.code, 1, "{host} {flags:?}: {}\n{}", result.stdout, result.stderr);
                assert!(result.stderr.contains("R608:"), "{host} {flags:?}: {}", result.stderr);
                assert!(!result.stdout.contains("COMPLETE"));
            }
            result.directory.complete();
        }
    }
}

#[test]
fn static_configuration_requires_integer_ports_and_array_domains() {
    for flags in MODES {
        let mut arguments = flags.to_vec();
        arguments.push("--check");
        let result = run("../diagnostics/mail_configuration_field_types.xcx", &arguments, &[]);
        assert_eq!(result.code, 1, "{flags:?}: {}\n{}", result.stdout, result.stderr);
        let diagnostics = format!("{}\n{}", result.stdout, result.stderr);
        assert_eq!(diagnostics.matches("[S103]").count(), 3, "{flags:?}: {diagnostics}");
        result.directory.complete();
    }
}
