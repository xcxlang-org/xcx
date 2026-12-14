use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use xcx::deploy::{self, DeployErrorKind, DeploymentPlan, ExportKind, Preparation, RuntimeTrust, TargetPlatform};

const IMAGE: &str = "xcx-runtime@sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0";
const HANDLER: &str = "fiber handle(json: req -> json) { yield net.respond(200, <<< {\"ok\":true} >>>); return <<< {} >>>; }\n";
const SERVER: &str = "serve: api { host = \"0.0.0.0\", port = 8080, routes = [\"*\" :: handle] }\n";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture { root: PathBuf }

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("xcx phase4 żółć {} {}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let fixture = Self { root };
        fixture.write("app.xcx", &format!("{HANDLER}{SERVER}"));
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn args(&self, extras: &[&str]) -> Vec<OsString> {
        ["docker", "app.xcx", "--name", "my-api", "--runtime-image", IMAGE]
            .into_iter().chain(extras.iter().copied()).map(OsString::from).collect()
    }

    fn plan(&self, extras: &[&str]) -> DeploymentPlan {
        match deploy::prepare(&self.args(extras), &self.root, None).unwrap() {
            Preparation::Planned(plan) => plan,
            Preparation::Help(_) => panic!("Expected a deployment plan"),
        }
    }

    fn fails(&self, extras: &[&str]) -> DeployErrorKind {
        match deploy::prepare(&self.args(extras), &self.root, None) {
            Err(error) => error.kind(),
            Ok(_) => panic!("Expected deployment validation to fail"),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { fs::remove_dir_all(&self.root).unwrap(); }
}

#[test]
fn default_plan_is_explicit_and_does_not_write_or_execute() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", &format!("{HANDLER}store.write(\"sentinel.txt\", \"executed\");\n@wait 60000;\n{SERVER}"));
    let plan = fixture.plan(&["--dry-run", "--env", "XCX_PHASE4_UNSET_VARIABLE"]);
    assert_eq!(plan.name(), "my-api");
    assert_eq!(plan.entry().as_str(), "app.xcx");
    assert_eq!(plan.output().as_str(), "deploy/docker");
    assert_eq!(plan.container_port(), 8080);
    assert_eq!(plan.publish_port(), 8080);
    assert_eq!(plan.publish_host().to_string(), "127.0.0.1");
    assert_eq!(plan.listener_host(), Some("0.0.0.0"));
    assert_eq!(plan.memory_bytes(), 512 * 1024 * 1024);
    assert_eq!(plan.cpu_millis(), 1000);
    assert_eq!(plan.pids_limit(), 256);
    assert_eq!(plan.restart_policy(), "no");
    assert_eq!(plan.runtime().trust(), RuntimeTrust::OperatorSupplied);
    assert_eq!(plan.runtime().release(), "5.0a");
    assert!(plan.runtime().reference().ends_with(IMAGE.split('@').nth(1).unwrap()));
    assert!(plan.dry_run());
    assert!(!fixture.root.join("sentinel.txt").exists());
    assert!(!fixture.root.join("deploy").exists());
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
    plan.verify_inputs().unwrap();
}

#[test]
fn help_does_not_require_files_or_a_runtime_image() {
    for arguments in [vec!["--help"], vec!["docker", "--help"], vec!["docker", "missing.xcx", "--help"]] {
        let arguments: Vec<_> = arguments.into_iter().map(OsString::from).collect();
        let result = deploy::prepare(&arguments, Path::new("missing root"), None).unwrap();
        assert!(matches!(result, Preparation::Help(text) if text.contains("--container-port")));
    }
}

#[test]
fn missing_qualified_runtime_fails_without_a_fallback() {
    let fixture = Fixture::new();
    let args: Vec<_> = ["docker", "app.xcx", "--name", "my-api"].into_iter().map(OsString::from).collect();
    let error = deploy::prepare(&args, &fixture.root, None).err().unwrap();
    assert_eq!(error.kind(), DeployErrorKind::Missing);
    assert_eq!(error.exit_code(), 6);
}

#[test]
fn invalid_scalar_and_repeat_options_fail() {
    let fixture = Fixture::new();
    for extras in [
        vec!["--unknown"], vec!["--name", "other"], vec!["--root"], vec!["--publish-port", "0"],
        vec!["--publish-port", "65536"], vec!["--publish-port", "+8080"], vec!["--publish-host", "localhost"],
        vec!["--memory", "0"], vec!["--memory", "18446744073709551615g"], vec!["--cpus", "NaN"],
        vec!["--cpus", "inf"], vec!["--cpus", "0"], vec!["--cpus", "0.0001"], vec!["--cpus", "1e3"],
        vec!["--pids-limit", "-1"], vec!["--restart", "always"], vec!["--env", "PASSWORD=value"],
        vec!["--env", "A", "--env", "A"], vec!["--data-dir", "db=data", "--data-dir", "db=other"],
        vec!["--dry-run", "--dry-run"], vec!["second.xcx"],
    ] { assert_eq!(fixture.fails(&extras), DeployErrorKind::Arguments, "{extras:?}"); }
}

#[test]
fn digest_and_platform_boundaries_are_checked() {
    let fixture = Fixture::new();
    for image in ["xcx-runtime:local", "xcx-runtime@sha256:abc", "https://example.com/image@sha256:123", "image\nFROM other"] {
        let mut arguments = fixture.args(&[]);
        arguments[5] = image.into();
        assert_eq!(deploy::prepare(&arguments, &fixture.root, None).err().unwrap().kind(), DeployErrorKind::Arguments);
    }
    assert_eq!(fixture.fails(&["--platform", "windows/amd64"]), DeployErrorKind::Unsupported);
    assert_eq!(fixture.plan(&["--platform", "linux/arm64"]).runtime().platform(), TargetPlatform::LinuxArm64);
    assert_eq!(fixture.plan(&["--platform", "linux/amd64"]).runtime().platform(), TargetPlatform::LinuxAmd64);
}

#[test]
fn exact_quotas_and_explicit_network_settings_are_retained() {
    let fixture = Fixture::new();
    let plan = fixture.plan(&["--memory", "2g", "--cpus", "0.125", "--pids-limit", "512", "--publish-port", "9000", "--publish-host", "::1", "--restart", "on-failure"]);
    assert_eq!(plan.memory_bytes(), 2 * 1024 * 1024 * 1024);
    assert_eq!(plan.cpu_millis(), 125);
    assert_eq!(plan.pids_limit(), 512);
    assert_eq!(plan.publish_port(), 9000);
    assert_eq!(plan.publish_host().to_string(), "::1");
    assert_eq!(plan.restart_policy(), "on-failure");
}

#[test]
fn dynamic_listener_requires_an_explicit_port_and_runtime_verification() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", &format!("{HANDLER}i: listening_port = 8080; s: listening_host = \"0.0.0.0\";\nserve: api {{ host = listening_host, port = listening_port, routes = [\"*\" :: handle] }}"));
    assert_eq!(fixture.fails(&[]), DeployErrorKind::Arguments);
    let plan = fixture.plan(&["--container-port", "8080"]);
    assert!(plan.requires_port_verification());
    assert!(plan.requires_host_verification());
    assert_eq!(plan.listener_host(), None);
    assert_eq!(fixture.fails(&["--container-port", "8081", "--container-port", "8080"]), DeployErrorKind::Arguments);
}

#[test]
fn literal_port_mismatch_and_container_loopback_are_rejected() {
    let fixture = Fixture::new();
    assert_eq!(fixture.fails(&["--container-port", "8081"]), DeployErrorKind::Arguments);
    for host in ["127.0.0.1", "::1", "localhost"] {
        fixture.write("app.xcx", &format!("{HANDLER}serve: api {{ host = \"{host}\", port = 8080, routes = [\"*\" :: handle] }}"));
        assert_eq!(fixture.fails(&[]), DeployErrorKind::Source);
    }
    fixture.write("app.xcx", &format!("{HANDLER}serve: api {{ port = 8080, routes = [\"*\" :: handle] }}"));
    assert_eq!(fixture.fails(&[]), DeployErrorKind::Source);
}

#[test]
fn conditional_multiple_and_nonterminal_servers_are_outside_scope() {
    let fixture = Fixture::new();
    for source in [
        format!("{HANDLER}if (true) then {SERVER} end"),
        format!("{HANDLER}{SERVER}{SERVER}"),
        format!("{HANDLER}{SERVER}>! 1;"),
        format!("{HANDLER}>! 1;"),
    ] {
        fixture.write("app.xcx", &source);
        assert!(matches!(fixture.fails(&[]), DeployErrorKind::Source | DeployErrorKind::Unsupported));
    }
}

#[test]
fn assets_are_hashed_without_decoding_and_empty_directories_remain() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.root.join("public/empty")).unwrap();
    fs::write(fixture.root.join("public/icon.bin"), [0u8, 255, 1]).unwrap();
    let plan = fixture.plan(&["--asset", "public"]);
    let file = plan.entries().iter().find(|entry| entry.path().as_str() == "public/icon.bin").unwrap();
    assert_eq!(file.bytes(), 3);
    assert_eq!(file.kind(), ExportKind::File);
    assert_eq!(file.sha256().unwrap().len(), 64);
    assert!(plan.entries().iter().any(|entry| entry.path().as_str() == "public/empty" && entry.kind() == ExportKind::Directory));
    fs::write(fixture.root.join("public/icon.bin"), [0u8, 254, 1]).unwrap();
    assert_eq!(plan.verify_inputs().unwrap_err().kind(), DeployErrorKind::Changed);
}

#[test]
fn added_asset_directory_entries_invalidate_a_plan() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.root.join("assets")).unwrap();
    let plan = fixture.plan(&["--asset", "assets"]);
    fixture.write("assets/new.txt", "new");
    assert_eq!(plan.verify_inputs().unwrap_err().kind(), DeployErrorKind::Changed);
}

#[test]
fn volumes_are_stable_and_declaration_order_does_not_change_inventory() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "a");
    fixture.write("z.txt", "z");
    let first = fixture.plan(&["--data-dir", "uploads=uploads", "--data-dir", "db=data", "--asset", "z.txt", "--asset", "a.txt", "--env", "Z", "--env", "A"]);
    let second = fixture.plan(&["--data-dir", "db=data", "--env", "A", "--asset", "a.txt", "--data-dir", "uploads=uploads", "--asset", "z.txt", "--env", "Z"]);
    assert_eq!(first.data_directories(), second.data_directories());
    assert_eq!(first.environment_names(), second.environment_names());
    let describe = |plan: &DeploymentPlan| plan.entries().iter().map(|entry| (entry.path().as_str().to_string(), entry.sha256().map(str::to_string))).collect::<Vec<_>>();
    assert_eq!(describe(&first), describe(&second));
    assert!(!fixture.root.join("data").exists());
}

#[test]
fn output_assets_and_writable_data_cannot_overlap() {
    let fixture = Fixture::new();
    for extras in [
        vec!["--data-dir", "db=data", "--data-dir", "backup=data/backup"],
        vec!["--data-dir", "db=deploy"], vec!["--asset", "deploy"],
        vec!["--data-dir", "db=data", "--asset", "data/secret.bin"],
        vec!["--asset", "public", "--asset", "public/item.txt"],
        vec!["--output", "../outside"], vec!["--asset", "../outside"], vec!["--data-dir", "db=../outside"],
    ] { assert_eq!(fixture.fails(&extras), DeployErrorKind::Arguments, "{extras:?}"); }
    assert_eq!(fixture.fails(&["--output", "app.xcx"]), DeployErrorKind::Conflict);
}

#[test]
fn private_inputs_and_writable_sources_fail_before_decoding() {
    let fixture = Fixture::new();
    fixture.write("app.xcx", "include \"data/private.xcx\";");
    fs::create_dir(fixture.root.join("data")).unwrap();
    fs::write(fixture.root.join("data/private.xcx"), [255u8]).unwrap();
    assert_eq!(fixture.fails(&["--data-dir", "db=data"]), DeployErrorKind::Source);
    for name in [".env", ".env.production", ".ssh/key", ".xcx-stage-old/input"] {
        assert_eq!(fixture.fails(&["--asset", name]), DeployErrorKind::Arguments);
    }
}

#[test]
fn source_changes_are_detected_after_the_inspection_session_is_gone() {
    let fixture = Fixture::new();
    let plan = fixture.plan(&[]);
    fixture.write("app.xcx", &format!("{HANDLER}>! 42;\n{SERVER}"));
    assert_eq!(plan.verify_inputs().unwrap_err().kind(), DeployErrorKind::Changed);
}

#[test]
fn portable_case_and_unicode_collisions_are_rejected() {
    let fixture = Fixture::new();
    fixture.write("Straße.txt", "a");
    fixture.write("STRASSE.txt", "b");
    assert_eq!(fixture.fails(&["--asset", "Straße.txt", "--asset", "STRASSE.txt"]), DeployErrorKind::Arguments);
    for name in ["CON.txt", "AUX", "com1.bin", "bad|name", "trailing."] {
        assert_eq!(fixture.fails(&["--asset", name]), DeployErrorKind::Arguments);
    }
    fixture.write("é.txt", "a");
    fixture.write("e\u{301}.txt", "b");
    assert_eq!(fixture.fails(&["--asset", "é.txt", "--asset", "e\u{301}.txt"]), DeployErrorKind::Arguments);
}

#[test]
fn bundled_library_mapping_preserves_math_redirects_and_origins() {
    let fixture = Fixture::new();
    let library = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("lib");
    fixture.write("app.xcx", &format!("include \"math.xcx\" as m;\n{HANDLER}>! m.sqrt_f(16.0);\n{SERVER}"));
    let plan = match deploy::prepare(&fixture.args(&[]), &fixture.root, Some(&library)).unwrap() {
        Preparation::Planned(plan) => plan,
        _ => panic!("Expected a plan"),
    };
    assert!(plan.entries().iter().any(|entry| entry.path().as_str() == "lib/mathlib/src/math.xcx"));
    plan.verify_inputs().unwrap();
}

#[test]
fn nested_in_root_parent_includes_remain_relocatable() {
    let fixture = Fixture::new();
    fixture.write("shared/helper.xcx", "func number(-> i) { return 1; }");
    fixture.write("src/helper.xcx", "include \"../shared/helper.xcx\";");
    fixture.write("app.xcx", &format!("include \"src/helper.xcx\";\n{HANDLER}>! number();\n{SERVER}"));
    let plan = fixture.plan(&[]);
    assert!(plan.entries().iter().any(|entry| entry.path().as_str() == "shared/helper.xcx"));
}

#[test]
fn absolute_include_literals_cannot_leak_host_paths_into_a_bundle() {
    let fixture = Fixture::new();
    fixture.write("helper.xcx", "func number(-> i) { return 1; }");
    let include = fixture.root.join("helper.xcx").to_string_lossy().trim_start_matches("\\\\?\\").replace('\\', "/");
    fixture.write("app.xcx", &format!("include \"{include}\";\n{HANDLER}{SERVER}"));
    assert_eq!(fixture.fails(&[]), DeployErrorKind::Arguments);
}

#[test]
fn all_coalesced_source_origins_remain_part_of_input_verification() {
    let fixture = Fixture::new();
    fixture.write("lib/shared.xcx", "func number(-> i) { return 1; }");
    fixture.write("bundled/VERSION", "5.0a\n");
    fixture.write("bundled/shared.xcx", "func number(-> i) { return 1; }");
    fixture.write("bundled/outer.xcx", "include \"shared.xcx\";");
    fixture.write("app.xcx", &format!("include \"shared.xcx\" as local; include \"outer.xcx\" as bundle;\n{HANDLER}{SERVER}"));
    let library = fixture.root.join("bundled");
    let plan = match deploy::prepare(&fixture.args(&[]), &fixture.root, Some(&library)).unwrap() {
        Preparation::Planned(plan) => plan,
        _ => panic!("Expected a plan"),
    };
    assert_eq!(plan.entries().iter().filter(|entry| entry.path().as_str() == "lib/shared.xcx").count(), 1);
    fixture.write("bundled/shared.xcx", "func number(-> i) { return 2; }");
    assert_eq!(plan.verify_inputs().unwrap_err().kind(), DeployErrorKind::Changed);
}

#[test]
fn library_version_must_match_and_remains_verified() {
    let fixture = Fixture::new();
    fixture.write("bundled/VERSION", "4.4.1");
    let library = fixture.root.join("bundled");
    assert_eq!(deploy::prepare(&fixture.args(&[]), &fixture.root, Some(&library)).err().unwrap().kind(), DeployErrorKind::Source);
    fixture.write("bundled/VERSION", "5.0a");
    let plan = match deploy::prepare(&fixture.args(&[]), &fixture.root, Some(&library)).unwrap() {
        Preparation::Planned(plan) => plan,
        _ => panic!("Expected a plan"),
    };
    fixture.write("bundled/VERSION", "4.4.1");
    assert_eq!(plan.verify_inputs().unwrap_err().kind(), DeployErrorKind::Changed);
}

#[test]
fn oversized_assets_are_rejected_from_metadata_before_reading() {
    let fixture = Fixture::new();
    let file = fs::File::create(fixture.root.join("large.bin")).unwrap();
    file.set_len(256 * 1024 * 1024 + 1).unwrap();
    drop(file);
    assert_eq!(fixture.fails(&["--asset", "large.bin"]), DeployErrorKind::Limit);
}

#[cfg(unix)]
#[test]
fn symbolic_asset_and_output_components_are_rejected() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    fixture.write("safe.txt", "safe");
    symlink("safe.txt", fixture.root.join("link.txt")).unwrap();
    assert_eq!(fixture.fails(&["--asset", "link.txt"]), DeployErrorKind::Source);
    fs::create_dir(fixture.root.join("real")).unwrap();
    symlink("real", fixture.root.join("linked")).unwrap();
    assert_eq!(fixture.fails(&["--output", "linked/bundle"]), DeployErrorKind::Source);
}

#[cfg(unix)]
#[test]
fn an_unreadable_asset_is_not_silently_dropped() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    fixture.write("private.bin", "private");
    let path = fixture.root.join("private.bin");
    let permissions = fs::metadata(&path).unwrap().permissions();
    fs::set_permissions(&path, fs::Permissions::from_mode(0)).unwrap();
    let kind = fixture.fails(&["--asset", "private.bin"]);
    fs::set_permissions(&path, permissions).unwrap();
    assert_eq!(kind, DeployErrorKind::Io);
}
