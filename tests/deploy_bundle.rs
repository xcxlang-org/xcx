use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::sync::atomic::{AtomicUsize, Ordering};
use xcx::deploy::{self, DeployErrorKind, DeploymentPlan, ExportResult, Preparation};

const IMAGE: &str = "docker.io/library/xcx-runtime@sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0";
const HANDLER: &str = "fiber handle(json: req -> json) { yield net.respond(200, <<< {\"ok\":true} >>>); return <<< {} >>>; }\n";
const SERVER: &str = "serve: api { host = \"0.0.0.0\", port = 8080, routes = [\"*\" :: handle] }\n";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture { root: PathBuf }

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("xcx phase5 żółć {} {}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        let fixture = Self { root: root.canonicalize().unwrap() };
        fixture.write("app.xcx", format!("{HANDLER}{SERVER}"));
        fixture
    }

    fn write(&self, relative: &str, bytes: impl AsRef<[u8]>) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn plan(&self, extra: &[&str]) -> DeploymentPlan {
        self.entry_plan("app.xcx", extra)
    }

    fn entry_plan(&self, entry: &str, extra: &[&str]) -> DeploymentPlan {
        let args: Vec<OsString> = ["docker", entry, "--name", "my-api", "--platform", "linux/amd64", "--runtime-image", IMAGE]
            .into_iter().chain(extra.iter().copied()).map(OsString::from).collect();
        match deploy::prepare(&args, &self.root, None).unwrap() {
            Preparation::Planned(plan) => plan,
            Preparation::Help(_) => panic!("Expected a plan"),
        }
    }

    fn output(&self) -> PathBuf { self.root.join("deploy/docker") }

    fn bundle(&self, extra: &[&str]) -> PathBuf {
        assert_eq!(deploy::export(&self.plan(extra)).unwrap(), ExportResult::Written);
        self.output()
    }

    fn manifest(&self) -> Value { serde_json::from_slice(&fs::read(self.output().join("deployment.json")).unwrap()).unwrap() }

    fn no_staging(&self) {
        if self.root.join("deploy").exists() {
            for entry in fs::read_dir(self.root.join("deploy")).unwrap() {
                assert!(!entry.unwrap().file_name().to_string_lossy().starts_with(".xcx-stage-"));
            }
        }
    }
}

impl Drop for Fixture { fn drop(&mut self) { fs::remove_dir_all(&self.root).unwrap(); } }

fn tree(root: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn visit(root: &Path, relative: &Path, result: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in fs::read_dir(root.join(relative)).unwrap() {
            let entry = entry.unwrap();
            let relative = relative.join(entry.file_name());
            let path = relative.to_str().unwrap().replace('\\', "/");
            if entry.file_type().unwrap().is_dir() {
                result.insert(path, None);
                visit(root, &relative, result);
            } else { result.insert(path, Some(fs::read(entry.path()).unwrap())); }
        }
    }
    let mut result = BTreeMap::new();
    visit(root, Path::new(""), &mut result);
    result
}

#[test]
fn export_is_offline_and_never_executes_application_initialization() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", format!("{HANDLER}store.write(\"executed.txt\", \"yes\");\n@wait 60000;\n{SERVER}"));
    let source = fs::read(fixture.root.join("app.xcx")).unwrap();
    let output = fixture.bundle(&[]);
    assert!(!fixture.root.join("executed.txt").exists());
    assert_eq!(fs::read(output.join("build/app/app.xcx")).unwrap(), source);
    assert!(!output.join("build/app/executed.txt").exists());
    fixture.no_staging();
}

#[test]
fn dry_run_validates_rendering_without_creating_parents_or_files() {
    let fixture = Fixture::new();
    let before = tree(&fixture.root);
    assert_eq!(deploy::export(&fixture.plan(&["--dry-run", "--env", "XCX_PHASE5_NOT_READ"])).unwrap(), ExportResult::DryRun);
    assert_eq!(tree(&fixture.root), before);
}

#[test]
fn manifest_describes_actual_bytes_and_excludes_host_identity_and_self_hash() {
    let fixture = Fixture::new();
    fixture.bundle(&[]);
    let manifest = fixture.manifest();
    assert_eq!(manifest["schema"], 1);
    assert_eq!(manifest["runtime"]["trust"], "operator_supplied");
    assert_eq!(manifest["runtime"]["image"], IMAGE);
    assert_eq!(manifest["entry"], "app.xcx");
    let inventory = manifest["inventory"].as_object().unwrap();
    assert!(!inventory.contains_key("deployment.json"));
    let actual = tree(&fixture.output());
    assert_eq!(inventory.len() + 1, actual.len());
    for (path, record) in inventory {
        match &actual[path] {
            None => { assert_eq!(record["kind"], "directory"); assert!(record.get("sha256").is_none()); }
            Some(bytes) => {
                assert_eq!(record["kind"], "file");
                assert_eq!(record["bytes"], bytes.len() as u64);
                assert_eq!(record["sha256"], format!("{:x}", Sha256::digest(bytes)));
            }
        }
    }
    let text = fs::read_to_string(fixture.output().join("deployment.json")).unwrap();
    assert!(!text.contains(fixture.root.to_str().unwrap()));
    assert!(!text.contains(".xcx-stage-"));
    assert!(manifest.get("timestamp").is_none());
}

#[test]
fn compose_uses_explicit_restrictions_and_runtime_environment_declarations() {
    let fixture = Fixture::new();
    fixture.bundle(&["--env", "XCX_PHASE5_NOT_READ", "--cpus", "0.125", "--memory", "64m", "--pids-limit", "64"]);
    let compose: Value = yaml_serde::from_slice(&fs::read(fixture.output().join("compose.yaml")).unwrap()).unwrap();
    let service = &compose["services"]["app"];
    assert_eq!(service["build"]["context"], "./build");
    assert_eq!(service["platform"], "linux/amd64");
    assert_eq!(service["user"], "10001:10001");
    assert_eq!(service["working_dir"], "/app");
    assert_eq!(service["init"], true);
    assert_eq!(service["read_only"], true);
    assert_eq!(service["cap_drop"], serde_json::json!(["ALL"]));
    assert_eq!(service["security_opt"], serde_json::json!(["no-new-privileges:true"]));
    assert_eq!(service["environment"]["XCX_PHASE5_NOT_READ"], "${XCX_PHASE5_NOT_READ?XCX_PHASE5_NOT_READ must be supplied}");
    assert_eq!(service["ports"][0]["host_ip"], "127.0.0.1");
    assert_eq!(service["mem_limit"], 64 * 1024 * 1024);
    assert_eq!(service["memswap_limit"], service["mem_limit"]);
    assert_eq!(service["cpus"], "0.125");
    assert_eq!(service["pids_limit"], 64);
    assert_eq!(service["restart"], "no");
    assert_eq!(service["stop_signal"], "SIGTERM");
    assert!(service.get("volumes").is_none());
    assert!(compose.get("volumes").is_none());
    assert!(service.get("healthcheck").is_none());
}

#[test]
fn effective_inputs_produce_identical_bundle_bytes_across_roots_and_flag_order() {
    let first = Fixture::new();
    let second = Fixture::new();
    first.bundle(&["--data-dir", "uploads=var/uploads", "--data-dir", "db=var/db", "--env", "Z_LAST", "--env", "A_FIRST"]);
    second.bundle(&["--env", "A_FIRST", "--data-dir", "db=var/db", "--env", "Z_LAST", "--data-dir", "uploads=var/uploads"]);
    assert_eq!(tree(&first.output()), tree(&second.output()));
}

#[test]
fn empty_asset_directories_and_binary_bytes_are_preserved() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.root.join("assets/empty")).unwrap();
    let bytes: Vec<u8> = (0..200000).map(|index| (index % 256) as u8).collect();
    fixture.write("assets/blob.bin", &bytes);
    fixture.bundle(&["--asset", "assets"]);
    assert_eq!(fs::read(fixture.output().join("build/app/assets/blob.bin")).unwrap(), bytes);
    assert!(fixture.output().join("build/app/assets/empty").is_dir());
}

#[test]
fn relative_include_layout_is_relocatable_without_rewriting() {
    let fixture = Fixture::new();
    fixture.write("shared.xcx", "func value(-> i) { return 7; }\n");
    let source = format!("include \"../shared.xcx\";\n{HANDLER}{SERVER}");
    fixture.write("src/server.xcx", &source);
    let plan = fixture.entry_plan("src/server.xcx", &[]);
    assert_eq!(deploy::export(&plan).unwrap(), ExportResult::Written);
    assert_eq!(fs::read_to_string(fixture.output().join("build/app/src/server.xcx")).unwrap(), source);
    assert!(fixture.output().join("build/app/shared.xcx").is_file());
    let dockerfile = fs::read_to_string(fixture.output().join("build/Dockerfile")).unwrap();
    let entrypoint = dockerfile.lines().find_map(|line| line.strip_prefix("ENTRYPOINT ")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(entrypoint).unwrap(), serde_json::json!(["/opt/xcx/bin/xcx", "./src/server.xcx"]));
}

#[test]
fn entrypoint_arguments_preserve_dollars_spaces_quotes_and_leading_dash() {
    let fixture = Fixture::new();
    let entry = "-żółć ${NO_EXPANSION} 'quoted'.xcx";
    fixture.write(entry, format!("{HANDLER}{SERVER}"));
    let plan = fixture.entry_plan(&format!("./{entry}"), &[]);
    assert_eq!(deploy::export(&plan).unwrap(), ExportResult::Written);
    let dockerfile = fs::read_to_string(fixture.output().join("build/Dockerfile")).unwrap();
    let entrypoint = dockerfile.lines().find_map(|line| line.strip_prefix("ENTRYPOINT ")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(entrypoint).unwrap()[1], format!("./{entry}"));
    assert!(dockerfile.ends_with("CMD []\n"));
    assert!(!dockerfile.lines().any(|line| line.starts_with("RUN ")));
}

#[test]
fn literal_dollars_in_volume_paths_are_distinct_from_environment_interpolation() {
    let fixture = Fixture::new();
    fixture.bundle(&["--data-dir", "db=var/${LITERAL}", "--env", "REQUIRED"]);
    let compose: Value = yaml_serde::from_slice(&fs::read(fixture.output().join("compose.yaml")).unwrap()).unwrap();
    assert_eq!(compose["services"]["app"]["volumes"][0]["target"], "/app/var/$${LITERAL}");
    assert_eq!(compose["services"]["app"]["environment"]["REQUIRED"], "${REQUIRED?REQUIRED must be supplied}");
    assert!(fixture.output().join("build/writable/var/${LITERAL}").is_dir());
    assert_eq!(fixture.manifest()["data_directories"]["db"], "var/${LITERAL}");
}

#[test]
fn writable_layout_does_not_export_existing_database_contents() {
    let fixture = Fixture::new();
    fixture.write("var/db/private.db", "DO_NOT_EXPORT_DATABASE");
    fixture.write("var/config.xcx", "func configured(-> i) { return 1; }\n");
    fixture.write("app.xcx", format!("include \"var/config.xcx\";\n{HANDLER}{SERVER}"));
    fixture.bundle(&["--data-dir", "db=var/db"]);
    assert!(fixture.output().join("build/writable/var/db").is_dir());
    assert_eq!(fs::read_dir(fixture.output().join("build/writable/var/db")).unwrap().count(), 0);
    assert!(!fixture.output().join("build/app/var/db/private.db").exists());
    let dockerfile = fs::read_to_string(fixture.output().join("build/Dockerfile")).unwrap();
    assert!(dockerfile.find("--chown=10001:10001").unwrap() < dockerfile.find("--chown=0:0").unwrap());
    assert_eq!(fs::read_to_string(fixture.root.join("var/db/private.db")).unwrap(), "DO_NOT_EXPORT_DATABASE");
}

#[test]
fn unchanged_complete_bundle_is_a_noop() {
    let fixture = Fixture::new();
    fixture.bundle(&[]);
    let before = tree(&fixture.output());
    let modified = fs::metadata(fixture.output().join("compose.yaml")).unwrap().modified().unwrap();
    assert_eq!(deploy::export(&fixture.plan(&[])).unwrap(), ExportResult::Identical);
    assert_eq!(tree(&fixture.output()), before);
    assert_eq!(fs::metadata(fixture.output().join("compose.yaml")).unwrap().modified().unwrap(), modified);
    fixture.no_staging();
}

#[test]
fn manual_edits_are_conflicts_without_replacement() {
    let fixture = Fixture::new();
    fixture.bundle(&[]);
    fixture.write("deploy/docker/compose.yaml", "manual content\n");
    let before = tree(&fixture.output());
    assert_eq!(deploy::export(&fixture.plan(&[])).unwrap_err().kind(), DeployErrorKind::Conflict);
    assert_eq!(tree(&fixture.output()), before);
    fixture.no_staging();
}

#[test]
fn additional_files_and_empty_directories_are_conflicts() {
    for relative in ["manual.txt", "empty"] {
        let fixture = Fixture::new();
        fixture.bundle(&[]);
        if relative == "empty" { fs::create_dir(fixture.output().join(relative)).unwrap(); }
        else { fixture.write(&format!("deploy/docker/{relative}"), "keep"); }
        let before = tree(&fixture.output());
        assert_eq!(deploy::export(&fixture.plan(&[])).unwrap_err().kind(), DeployErrorKind::Conflict);
        assert_eq!(tree(&fixture.output()), before);
    }
}

#[test]
fn missing_managed_content_is_a_conflict() {
    let fixture = Fixture::new();
    fixture.bundle(&[]);
    fs::remove_file(fixture.output().join("build/app/app.xcx")).unwrap();
    let before = tree(&fixture.output());
    assert_eq!(deploy::export(&fixture.plan(&[])).unwrap_err().kind(), DeployErrorKind::Conflict);
    assert_eq!(tree(&fixture.output()), before);
}

#[test]
fn an_existing_empty_destination_is_not_owned() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.output()).unwrap();
    assert_eq!(deploy::export(&fixture.plan(&[])).unwrap_err().kind(), DeployErrorKind::Conflict);
    assert_eq!(fs::read_dir(fixture.output()).unwrap().count(), 0);
}

#[test]
fn dry_run_checks_existing_conflicts_without_writes() {
    let fixture = Fixture::new();
    fixture.bundle(&[]);
    assert_eq!(deploy::export(&fixture.plan(&["--dry-run"])).unwrap(), ExportResult::DryRun);
    fixture.write("deploy/docker/README.md", "operator notes");
    let before = tree(&fixture.output());
    assert_eq!(deploy::export(&fixture.plan(&["--dry-run"])).unwrap_err().kind(), DeployErrorKind::Conflict);
    assert_eq!(tree(&fixture.output()), before);
}

#[test]
fn changed_sources_abort_without_creating_output() {
    let fixture = Fixture::new();
    let plan = fixture.plan(&[]);
    fixture.write("app.xcx", format!("{HANDLER}>! \"changed\";\n{SERVER}"));
    assert_eq!(deploy::export(&plan).unwrap_err().kind(), DeployErrorKind::Changed);
    assert!(!fixture.root.join("deploy").exists());
}

#[test]
fn changed_binary_assets_abort_even_when_a_previous_bundle_exists() {
    let fixture = Fixture::new();
    fixture.write("asset.bin", b"before");
    fixture.bundle(&["--asset", "asset.bin"]);
    let plan = fixture.plan(&["--asset", "asset.bin"]);
    let before = tree(&fixture.output());
    fixture.write("asset.bin", b"after!");
    assert_eq!(deploy::export(&plan).unwrap_err().kind(), DeployErrorKind::Changed);
    assert_eq!(tree(&fixture.output()), before);
}

#[test]
fn original_source_changes_do_not_change_an_existing_snapshot() {
    let fixture = Fixture::new();
    fixture.bundle(&[]);
    let before = tree(&fixture.output());
    fixture.write("app.xcx", format!("{HANDLER}>! \"new version\";\n{SERVER}"));
    assert_eq!(tree(&fixture.output()), before);
    assert_eq!(deploy::export(&fixture.plan(&[])).unwrap_err().kind(), DeployErrorKind::Conflict);
    let next = fixture.plan(&["--output", "deploy/next"]);
    assert_eq!(deploy::export(&next).unwrap(), ExportResult::Written);
    assert_eq!(fs::read(fixture.root.join("deploy/next/build/app/app.xcx")).unwrap(), fs::read(fixture.root.join("app.xcx")).unwrap());
    assert_eq!(tree(&fixture.output()), before);
}

#[test]
fn unfinished_staging_is_reported_and_preserved() {
    let fixture = Fixture::new();
    let digest = format!("{:x}", Sha256::digest(b"deploy/docker"));
    let path = format!("deploy/.xcx-stage-{}-interrupted/keep.txt", &digest[..16]);
    fixture.write(&path, "keep this evidence");
    let before = tree(&fixture.root);
    let error = deploy::export(&fixture.plan(&[])).unwrap_err();
    assert_eq!(error.kind(), DeployErrorKind::Conflict);
    assert_eq!(error.recovery_path().unwrap().canonicalize().unwrap(), fixture.root.join(&path).parent().unwrap().canonicalize().unwrap());
    assert_eq!(tree(&fixture.root), before);
}

#[test]
fn unrelated_staging_and_existing_project_files_are_preserved() {
    let fixture = Fixture::new();
    fixture.write("deploy/.xcx-stage-unrelated/keep.txt", "other export");
    fixture.write("private.txt", "not selected");
    fixture.bundle(&[]);
    assert_eq!(fs::read_to_string(fixture.root.join("deploy/.xcx-stage-unrelated/keep.txt")).unwrap(), "other export");
    assert!(!fixture.output().join("build/app/private.txt").exists());
}

#[test]
fn selected_bundled_library_bytes_are_exported_and_version_checked() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", format!("include \"math.xcx\" as math;\n{HANDLER}>! math.abs_i(-7);\n{SERVER}"));
    let args: Vec<OsString> = ["docker", "app.xcx", "--name", "my-api", "--runtime-image", IMAGE]
        .into_iter().map(OsString::from).collect();
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("lib");
    let Preparation::Planned(plan) = deploy::prepare(&args, &fixture.root, Some(&library)).unwrap() else { panic!("Expected a plan"); };
    assert_eq!(deploy::export(&plan).unwrap(), ExportResult::Written);
    let copied: Vec<_> = plan.entries().iter().filter(|entry| entry.path().as_str().starts_with("lib/") && entry.sha256().is_some()).collect();
    assert!(!copied.is_empty());
    for entry in copied {
        let bytes = fs::read(fixture.output().join("build/app").join(entry.path().as_str())).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), entry.sha256().unwrap());
    }
    assert_eq!(deploy::export(&plan).unwrap(), ExportResult::Identical);
}

#[test]
fn selected_directory_membership_changes_abort_before_output() {
    let fixture = Fixture::new();
    fixture.write("assets/first.bin", "first");
    let plan = fixture.plan(&["--asset", "assets"]);
    fixture.write("assets/second.bin", "second");
    assert_eq!(deploy::export(&plan).unwrap_err().kind(), DeployErrorKind::Changed);
    assert!(!fixture.output().exists());
}

#[test]
fn simultaneous_identical_exports_publish_one_complete_bundle() {
    let fixture = Fixture::new();
    let plans = [fixture.plan(&[]), fixture.plan(&[])];
    let barrier = Arc::new(Barrier::new(2));
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = plans.iter().map(|plan| {
            let barrier = barrier.clone();
            scope.spawn(move || { barrier.wait(); deploy::export(plan) })
        }).collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect::<Vec<_>>()
    });
    assert_eq!(results.iter().filter(|result| matches!(result, Ok(ExportResult::Written))).count(), 1);
    assert!(results.iter().all(|result| matches!(result, Ok(ExportResult::Written | ExportResult::Identical))
        || result.as_ref().is_err_and(|error| error.kind() == DeployErrorKind::Conflict)));
    fixture.no_staging();
    assert_eq!(deploy::export(&fixture.plan(&[])).unwrap(), ExportResult::Identical);
}

#[test]
fn simultaneous_different_exports_never_replace_the_winner() {
    let fixture = Fixture::new();
    let plans = [fixture.plan(&["--publish-port", "8001"]), fixture.plan(&["--publish-port", "8002"])];
    let barrier = Arc::new(Barrier::new(2));
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = plans.iter().map(|plan| {
            let barrier = barrier.clone();
            scope.spawn(move || { barrier.wait(); deploy::export(plan) })
        }).collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect::<Vec<_>>()
    });
    assert_eq!(results.iter().filter(|result| matches!(result, Ok(ExportResult::Written))).count(), 1);
    let winner = if matches!(results[0], Ok(ExportResult::Written)) { 0 } else { 1 };
    assert_eq!(results[1 - winner].as_ref().unwrap_err().kind(), DeployErrorKind::Conflict);
    assert_eq!(fixture.manifest()["listener"]["publish_port"], 8001 + winner);
    fixture.no_staging();
    assert_eq!(deploy::export(&plans[winner]).unwrap(), ExportResult::Identical);
}

#[cfg(windows)]
#[test]
fn junctions_in_output_parents_or_existing_content_are_rejected() {
    for inside_bundle in [false, true] {
        let fixture = Fixture::new();
        let outside = Fixture::new();
        if inside_bundle { fixture.bundle(&[]); }
        let plan = fixture.plan(&[]);
        let link = if inside_bundle { fixture.output().join("build/app") } else { fixture.root.join("deploy") };
        if inside_bundle { fs::remove_dir_all(&link).unwrap(); }
        let result = std::process::Command::new("cmd").args(["/C", "mklink", "/J"])
            .arg(&link).arg(&outside.root).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stdout));
        let before = tree(&outside.root);
        let result = deploy::export(&plan);
        fs::remove_dir(&link).unwrap();
        assert_eq!(result.unwrap_err().kind(), DeployErrorKind::Conflict);
        assert_eq!(tree(&outside.root), before);
    }
}

#[cfg(unix)]
#[test]
fn output_parent_links_are_rejected_without_touching_the_target() {
    let fixture = Fixture::new();
    let outside = Fixture::new();
    let plan = fixture.plan(&[]);
    std::os::unix::fs::symlink(&outside.root, fixture.root.join("deploy")).unwrap();
    let before = tree(&outside.root);
    assert_eq!(deploy::export(&plan).unwrap_err().kind(), DeployErrorKind::Conflict);
    assert_eq!(tree(&outside.root), before);
}

#[cfg(unix)]
#[test]
fn links_inside_existing_output_are_conflicts() {
    let fixture = Fixture::new();
    fixture.bundle(&[]);
    fs::remove_file(fixture.output().join("build/app/app.xcx")).unwrap();
    std::os::unix::fs::symlink(fixture.root.join("app.xcx"), fixture.output().join("build/app/app.xcx")).unwrap();
    assert_eq!(deploy::export(&fixture.plan(&[])).unwrap_err().kind(), DeployErrorKind::Conflict);
    assert!(fs::symlink_metadata(fixture.output().join("build/app/app.xcx")).unwrap().file_type().is_symlink());
}

#[cfg(unix)]
#[test]
fn unwritable_destination_reports_failure_without_partial_output() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    fs::create_dir(fixture.root.join("deploy")).unwrap();
    fs::set_permissions(fixture.root.join("deploy"), fs::Permissions::from_mode(0o555)).unwrap();
    let result = deploy::export(&fixture.plan(&[]));
    fs::set_permissions(fixture.root.join("deploy"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(result.unwrap_err().kind(), DeployErrorKind::Io);
    assert!(!fixture.output().exists());
    fixture.no_staging();
}
