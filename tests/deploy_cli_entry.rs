#[path = "common/artifacts.rs"]
mod artifacts;

use std::ffi::OsString;
use std::fs;
use std::process::{Command, Output};

const XCX: &str = env!("CARGO_BIN_EXE_xcx");
const IMAGE: &str = "xcx-runtime@sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0";
const SERVER: &str = "fiber handle(json: req -> json) { yield net.respond(200, <<< {\"ok\": true} >>>); return <<< {} >>>; }\nserve: api { host = \"0.0.0.0\", port = 8080, routes = [\"*\" :: handle] }\n";

fn deployment(area: &artifacts::ArtifactDirectory, entry: OsString, extra: &[&str]) -> Output {
    Command::new(XCX).arg("deploy").arg("docker").arg(entry)
        .args(["--name", "test-api", "--platform", "linux/amd64", "--runtime-image", IMAGE])
        .arg("--root").arg(area.canonicalize().unwrap()).args(extra)
        .current_dir(area).env("PATH", area.join("no-programs"))
        .output().unwrap()
}

fn successful(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().replace('\r', "")
}

#[test]
fn binary_routes_deployment_help_before_runtime_or_source_initialization() {
    for args in [vec!["deploy", "--help"], vec!["deploy", "docker", "--help"],
        vec!["deploy", "docker", "missing.xcx", "--root", "missing-root", "--help"]]
    {
        let output = Command::new(XCX).args(args)
            .env("XCX_SHUTDOWN_GRACE_MS", "invalid").output().unwrap();
        let report = successful(output);
        assert!(report.contains("--runtime-image"));
        assert!(report.contains("--dry-run"));
    }
    let report = successful(Command::new(XCX).arg("--help").output().unwrap());
    assert!(report.contains("xcx deploy docker"));
}

#[test]
fn binary_preserves_deployment_argument_and_missing_input_exit_codes() {
    for args in [vec!["deploy"], vec!["deploy", "docker", "--invalid"], vec!["deploy", "kubernetes"]] {
        let output = Command::new(XCX).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("[deploy:arguments]"));
    }
    let area = artifacts::ArtifactDirectory::new("deploy_cli_entry");
    let output = deployment(&area, "missing.xcx".into(), &["--dry-run"]);
    assert_eq!(output.status.code(), Some(6), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("[deploy:missing]"));
    assert!(!area.join("deploy").exists());
    area.complete();
}

#[test]
fn binary_exports_offline_and_dry_run_does_not_create_output() {
    let area = artifacts::ArtifactDirectory::new("deploy_cli_entry");
    fs::write(area.join("app.xcx"), SERVER).unwrap();
    let report = successful(deployment(&area, "app.xcx".into(), &["--dry-run"]));
    assert!(report.starts_with("Deployment dry-run passed"));
    assert!(!area.join("deploy").exists());
    let report = successful(deployment(&area, "app.xcx".into(), &[]));
    assert!(report.starts_with("Deployment bundle created"));
    let path = area.join("deploy/docker/deployment.json");
    let manifest = fs::read(&path).unwrap();
    assert!(area.join("deploy/docker/build/Dockerfile").is_file());
    assert!(area.join("deploy/docker/compose.yaml").is_file());
    let report = successful(deployment(&area, "app.xcx".into(), &[]));
    assert!(report.starts_with("Deployment bundle is identical"));
    assert_eq!(manifest, fs::read(path).unwrap());
    area.complete();
}

#[test]
fn deployment_name_remains_available_as_an_escaped_script_entry_and_argument() {
    let area = artifacts::ArtifactDirectory::new("deploy_cli_entry");
    fs::write(area.join("deploy"), ">! \"script entry\";\n").unwrap();
    let output = Command::new(XCX).args(["--", "deploy"]).current_dir(&area).output().unwrap();
    assert_eq!(successful(output), "script entry\n");
    fs::write(area.join("args.xcx"), "array:s: values = env.args(); >! values.get(2);\n").unwrap();
    let output = Command::new(XCX).args(["args.xcx", "deploy"]).current_dir(&area).output().unwrap();
    assert_eq!(successful(output), "deploy\n");
    area.complete();
}

#[test]
fn binary_rejects_non_unicode_deployment_paths_without_a_panic() {
    #[cfg(unix)]
    let entry = {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(b"invalid\xff.xcx".to_vec())
    };
    #[cfg(windows)]
    let entry = {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[0xD800])
    };
    #[cfg(any(unix, windows))]
    {
        let area = artifacts::ArtifactDirectory::new("deploy_cli_entry");
        let output = deployment(&area, entry, &["--dry-run"]);
        assert_eq!(output.status.code(), Some(5), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("[deploy:source]"), "{stderr}");
        assert!(!stderr.contains("panicked"), "{stderr}");
        assert!(!area.join("deploy").exists());
        area.complete();
    }
}
