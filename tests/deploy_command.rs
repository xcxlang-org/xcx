use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use xcx::deploy::{self, DeployErrorKind};

const IMAGE: &str = "xcx-runtime@sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0";
const HANDLER: &str = "fiber handle(json: req -> json) { yield net.respond(200, <<< {\"ok\":true} >>>); return <<< {} >>>; }\n";
const SERVER: &str = "serve: api { host = \"0.0.0.0\", port = 8080, routes = [\"*\" :: handle] }\n";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture { root: PathBuf }

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("xcx phase6 żółć {} {}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        let fixture = Self { root: root.canonicalize().unwrap() };
        fixture.write("app.xcx", format!("{HANDLER}{SERVER}"));
        fixture
    }

    fn write(&self, name: &str, source: impl AsRef<[u8]>) {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }

    fn args(&self, entry: &str, extra: &[&str]) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["docker", entry, "--name", "my-api", "--platform", "linux/amd64", "--runtime-image", IMAGE, "--root"]
            .into_iter().map(OsString::from).collect();
        args.push(self.root.clone().into_os_string());
        args.extend(extra.iter().map(OsString::from));
        args
    }

    fn child(&self, args: &[OsString]) -> Output {
        let args: Vec<_> = args.iter().map(|arg| arg.to_str().unwrap()).collect();
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "command_process_helper", "--ignored", "--nocapture"])
            .env("XCX_DEPLOY_TEST_ARGS", serde_json::to_string(&args).unwrap())
            .env("XCX_PHASE6_VALUE", "runtime-value-must-not-be-exported")
            .env("PATH", self.root.join("no-programs"))
            .current_dir(&self.root).output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { fs::remove_dir_all(&self.root).unwrap(); }
}

#[test]
#[ignore = "Subprocess helper; invoked by command tests"]
fn command_process_helper() {
    let args: Vec<String> = serde_json::from_str(&std::env::var("XCX_DEPLOY_TEST_ARGS").unwrap()).unwrap();
    let args: Vec<_> = args.into_iter().map(OsString::from).collect();
    match deploy::run(&args) {
        Ok(report) => print!("{report}"),
        Err(error) => {
            eprintln!("{}", error.diagnostic());
            std::process::exit(error.exit_code());
        }
    }
}

#[test]
fn command_help_does_not_inspect_paths_or_select_a_runtime() {
    for args in [vec!["--help"], vec!["docker", "--help"], vec!["docker", "missing.xcx", "--root", "missing-directory", "--help"]] {
        let report = deploy::run(&args.into_iter().map(OsString::from).collect::<Vec<_>>()).unwrap();
        assert!(report.contains("--runtime-image"));
        assert!(report.contains("--data-dir"));
    }
}

#[test]
fn target_and_argument_errors_have_the_documented_exit_class() {
    for args in [vec![], vec!["Docker", "--help"], vec!["kubernetes", "--help"], vec!["docker", "--invalid"], vec!["docker", "--name"]] {
        let error = deploy::run(&args.into_iter().map(OsString::from).collect::<Vec<_>>()).unwrap_err();
        assert_eq!(error.kind(), DeployErrorKind::Arguments);
        assert_eq!(error.exit_code(), 2);
        assert!(error.diagnostic().starts_with("[deploy:arguments]"));
    }
}

#[test]
fn command_exports_offline_and_reports_identical_without_overwriting() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", format!("{HANDLER}store.write(\"executed.txt\", \"unexpected\");\n@wait 60000;\n{SERVER}"));
    let args = fixture.args("app.xcx", &["--env", "XCX_PHASE6_VALUE", "--data-dir", "db=var/db"]);
    let first = fixture.child(&args);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let stdout = String::from_utf8(first.stdout).unwrap();
    assert!(stdout.contains("Deployment bundle created"));
    assert!(stdout.contains("operator supplied"));
    assert!(stdout.contains("Required environment: XCX_PHASE6_VALUE"));
    assert!(stdout.contains("Persistent data: db -> \"var/db\""));
    assert!(stdout.contains("memory=536870912 bytes, cpu=1000 millicpus, pids=256"));
    assert!(!stdout.contains("runtime-value-must-not-be-exported"));
    assert!(!fixture.root.join("executed.txt").exists());
    assert!(!fixture.root.join("var").exists());
    let manifest = fs::read(fixture.root.join("deploy/docker/deployment.json")).unwrap();
    assert!(!String::from_utf8_lossy(&manifest).contains("runtime-value-must-not-be-exported"));
    let second = fixture.child(&args);
    assert!(second.status.success(), "{}", String::from_utf8_lossy(&second.stderr));
    assert!(String::from_utf8_lossy(&second.stdout).contains("Deployment bundle is identical"));
    assert_eq!(manifest, fs::read(fixture.root.join("deploy/docker/deployment.json")).unwrap());
}

#[test]
fn dry_run_validates_rendering_without_creating_any_output_parent() {
    let fixture = Fixture::new();
    let report = deploy::run(&fixture.args("app.xcx", &["--dry-run", "--output", "missing/parent/bundle"])).unwrap();
    assert!(report.starts_with("Deployment dry-run passed; no files were written"));
    assert!(report.contains("docker compose config --quiet"));
    assert!(!fixture.root.join("missing").exists());
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
}

#[test]
fn output_conflicts_are_not_successful_command_results() {
    let fixture = Fixture::new();
    fixture.write("deploy/docker/operator.txt", "preserve this");
    let result = fixture.child(&fixture.args("app.xcx", &[]));
    assert_eq!(result.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&result.stderr).contains("[deploy:conflict]"));
    assert!(!String::from_utf8_lossy(&result.stdout).contains("Deployment bundle created"));
    assert_eq!(fs::read_to_string(fixture.root.join("deploy/docker/operator.txt")).unwrap(), "preserve this");
}

#[test]
fn missing_entry_uses_exit_six_and_safe_admission_details() {
    let fixture = Fixture::new();
    let result = fixture.child(&fixture.args("missing.xcx", &[]));
    assert_eq!(result.status.code(), Some(6));
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("[deploy:missing]"));
    assert!(error.contains("Source input was not found"));
    assert!(!error.contains(fixture.root.to_str().unwrap()));
}

#[test]
fn nested_source_diagnostics_include_relative_location_without_source_values() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", format!("include \"private/module.xcx\";\n{HANDLER}{SERVER}"));
    fixture.write("private/module.xcx", "i: secret_field = \"credential-sentinel-927\";\n");
    let result = fixture.child(&fixture.args("app.xcx", &[]));
    assert_eq!(result.status.code(), Some(5));
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("[deploy:source]"));
    assert!(error.contains("module.xcx"));
    assert!(error.contains(":1:"));
    assert!(!error.contains("credential-sentinel-927"));
    assert!(!error.contains("secret_field"));
    assert!(!error.contains(fixture.root.to_str().unwrap()));
}

#[test]
fn parser_diagnostics_never_print_literal_payloads() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", "s: x = \"parser-secret-162\" + ;\n");
    let result = fixture.child(&fixture.args("app.xcx", &[]));
    assert_eq!(result.status.code(), Some(5));
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("app.xcx"));
    assert!(!error.contains("parser-secret-162"));
}

#[test]
fn native_arguments_preserve_spaces_unicode_and_dollar_signs() {
    let fixture = Fixture::new();
    fixture.write("kod żółć $api.xcx", format!("{HANDLER}{SERVER}"));
    let report = deploy::run(&fixture.args("kod żółć $api.xcx", &["--output", "wynik żółć $api"])).unwrap();
    assert!(report.contains("kod żółć $api.xcx"));
    assert!(fixture.root.join("wynik żółć $api/build/app/kod żółć $api.xcx").is_file());
}

#[cfg(unix)]
#[test]
fn native_pipe_in_path_is_not_an_argument_separator() {
    let fixture = Fixture::new();
    fixture.write("app|pipe.xcx", format!("{HANDLER}{SERVER}"));
    let error = deploy::run(&fixture.args("app|pipe.xcx", &[])).unwrap_err();
    assert_eq!(error.kind(), DeployErrorKind::Source);
    assert_eq!(error.exit_code(), 5);
    assert!(!fixture.root.join("deploy").exists());
}

#[cfg(unix)]
#[test]
fn non_utf8_native_paths_are_rejected_without_panicking_or_lossy_conversion() {
    use std::os::unix::ffi::OsStringExt;
    let fixture = Fixture::new();
    let name = OsString::from_vec(b"bad\xff.xcx".to_vec());
    match fs::write(fixture.root.join(&name), format!("{HANDLER}{SERVER}")) {
        Ok(()) => {}
        Err(error) if cfg!(target_os = "macos")
            && error.raw_os_error() == Some(libc::EILSEQ) => {}
        Err(error) => panic!("Failed to create the non-UTF-8 test file: {error}"),
    }
    let mut args = fixture.args("app.xcx", &[]);
    args[1] = name;
    let error = deploy::run(&args).unwrap_err();
    assert_eq!(error.kind(), DeployErrorKind::Source);
    assert_eq!(error.exit_code(), 5);
}

#[test]
fn dynamic_listener_report_requires_runtime_verification() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", format!("{HANDLER}s: listener = \"0.0.0.0\";\ni: port = 8080;\nserve: api {{ host = listener, port = port, routes = [\"*\" :: handle] }}"));
    let report = deploy::run(&fixture.args("app.xcx", &["--container-port", "8080", "--dry-run"])).unwrap();
    assert!(report.contains("Listener values require runtime verification"));
}
