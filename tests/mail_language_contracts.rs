#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
const CONFIG: &str = "host = \"localhost\", port = 587, from = \"sender@example.com\", allow = [\"example.com\"], dry_run = true";

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn execute(path: &Path, flags: &[&str], directory: &ArtifactDirectory) -> (i32, String, String) {
    let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx")).args(flags).arg(path)
        .env_remove("XCX_MAIL_ABSENT_USER").env_remove("XCX_MAIL_ABSENT_PASS")
        .current_dir(directory)
        .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
        .spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = process.0.try_wait().unwrap() { break status; }
        assert!(Instant::now() < deadline, "mail declaration timed out: {flags:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', "");
    let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
    (status.code().unwrap(), stdout, stderr)
}

fn source(program: &str, flags: &[&str]) -> (i32, String, String) {
    let directory = ArtifactDirectory::new("mail_language_contracts");
    let path = directory.join("declaration.xcx");
    std::fs::write(&path, program).unwrap();
    let result = execute(&path, flags, &directory);
    directory.complete();
    result
}

#[test]
fn handles_survive_copies_calls_hot_declarations_fibers_and_include_aliases() {
    for flags in MODES {
        for (fixture, expected) in [
            ("declaration_handles.xcx", "mail\ntrue\ntrue\nmail\nMail\ntrue\nmail\nCOMPLETE\n"),
            ("declaration_include.xcx", "mail\ntrue\nCOMPLETE\n"),
            ("declaration_json_allow.xcx", "mail\nCOMPLETE\n"),
        ] {
            let directory = ArtifactDirectory::new("mail_language_contracts");
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail").join(fixture);
            let (code, stdout, stderr) = execute(&path, flags, &directory);
            assert_eq!(code, 0, "{fixture} {flags:?}: {stdout}\n{stderr}");
            assert_eq!(stdout, expected, "{fixture} {flags:?}");
            assert!(stderr.is_empty(), "{fixture} {flags:?}: {stderr}");
            directory.complete();
        }
    }
}

#[test]
fn evaluated_configuration_errors_abort_and_recover_after_hot_calls() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("mail_language_contracts");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail/declaration_recovery.xcx");
        let (code, stdout, stderr) = execute(&path, flags, &directory);
        assert_eq!(code, 0, "{flags:?}: {stdout}\n{stderr}");
        assert!(stdout.contains("CAUGHT=R608:"), "{flags:?}: {stdout}");
        assert!(stdout.ends_with("mail\nCOMPLETE\n"), "{flags:?}: {stdout}");
        assert!(!stdout.contains("UNREACHABLE"), "{flags:?}: {stdout}");
        assert!(stderr.contains("R608:"), "{flags:?}: {stderr}");
        directory.complete();
    }
}

#[test]
fn static_field_domains_modes_and_credential_bindings_have_precise_diagnostics() {
    let cases = [
        (CONFIG.replace("host = \"localhost\", ", ""), "S504"),
        (CONFIG.replace("port = 587, ", ""), "S504"),
        (CONFIG.replace("from = \"sender@example.com\", ", ""), "S504"),
        (CONFIG.replace("allow = [\"example.com\"], ", ""), "S504"),
        (format!("{CONFIG}, port = 465"), "S504"),
        (format!("{CONFIG}, ca_file = \"ca.pem\""), "S504"),
        (CONFIG.replace("587", "0"), "S504"),
        (CONFIG.replace("587", "65536"), "S504"),
        (format!("{CONFIG}, rate = 0"), "S504"),
        (format!("{CONFIG}, retries = 4"), "S504"),
        (format!("{CONFIG}, tls = \"none\""), "S504"),
        (format!("{CONFIG}, allow_plaintext = true, tls = \"implicit\""), "S504"),
        (format!("{CONFIG}, user = env.get(\"U\")"), "S504"),
        (format!("{CONFIG}, user = \"secret\", pass = \"secret\""), "S501"),
        (format!("{CONFIG}, user = env.get(1), pass = env.get(\"P\")"), "S501"),
        (format!("{CONFIG}, user = env.get(\"\"), pass = env.get(\"P\")"), "S501"),
        (CONFIG.replace("[\"example.com\"]", "[]"), "S504"),
        (CONFIG.replace("[\"example.com\"]", "[\"*.example.com\"]"), "S504"),
        (CONFIG.replace("[\"example.com\"]", "[\"exämple.com\"]"), "S504"),
        (CONFIG.replace("port = 587", "port = \"587\""), "S103"),
        (CONFIG.replace("dry_run = true", "dry_run = 1"), "S103"),
    ];
    for flags in MODES {
        for (fields, diagnostic) in &cases {
            let (code, stdout, stderr) = source(&format!("mail: outbound {{ {fields} }}"), flags);
            assert_eq!(code, 1, "{fields} {flags:?}: {stdout}\n{stderr}");
            assert!(format!("{stdout}\n{stderr}").contains(&format!("[{diagnostic}]")), "{fields} {flags:?}: {stdout}\n{stderr}");
        }
    }
}

#[test]
fn handle_type_cannot_be_forged_or_implicitly_converted_to_json() {
    for program in [
        "mail: unconfigured;".to_owned(),
        "mail: forged = false;".to_owned(),
        format!("mail: outbound {{ {CONFIG} }} json: erased = outbound;"),
        "func missing_handle(-> mail) { >! \"missing\"; }".to_owned(),
    ] {
        let (code, stdout, stderr) = source(&program, &["--check"]);
        assert_eq!(code, 1, "{program}: {stdout}\n{stderr}");
        assert!(format!("{stdout}\n{stderr}").contains("[S50") || format!("{stdout}\n{stderr}").contains("[S103]"), "{stdout}\n{stderr}");
    }
}

#[test]
fn static_relay_policy_blocks_special_use_and_translated_metadata_addresses() {
    for address in ["0.0.0.0", "100.64.0.0", "100.127.255.255", "169.254.169.254", "168.63.129.16", "224.0.0.1", "::", "fd00:ec2::254", "::ffff:100.100.100.200", "64:ff9b::6440:1"] {
        let program = format!("mail: outbound {{ {} }}", CONFIG.replace("localhost", address));
        let (code, stdout, stderr) = source(&program, &["--check"]);
        assert_eq!(code, 1, "{address}: {stdout}\n{stderr}");
        assert!(format!("{stdout}\n{stderr}").contains("[S504]"), "{address}: {stdout}\n{stderr}");
    }
}
