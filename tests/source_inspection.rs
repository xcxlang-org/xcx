use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use xcx::frontend::project::{CheckedProject, ProjectError, inspect_project};
use xcx::frontend::source_loader::{SourceErrorKind, SourceLimits, SourceLoader, SourceOrigin};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let name = format!("xcx phase3 żółw {} {}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).expect("create unique project");
        Self(path.canonicalize().expect("canonical test root"))
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directories");
        fs::write(&path, bytes).expect("write new fixture");
        path
    }

    fn loader(&self, library: Option<&Path>, excluded: &[PathBuf], limits: SourceLimits) -> SourceLoader {
        SourceLoader::scoped(&self.0, library, excluded, limits).expect("scope")
    }

    fn inspect(&self, entry: &str) -> Result<CheckedProject, ProjectError> {
        inspect_project(Path::new(entry), self.loader(None, &[], SourceLimits::default()))
    }
}

impl Drop for Project {
    fn drop(&mut self) { fs::remove_dir_all(&self.0).expect("remove owned project"); }
}

fn failure(result: Result<CheckedProject, ProjectError>) -> ProjectError {
    match result { Ok(_) => panic!("inspection unexpectedly succeeded"), Err(error) => error }
}

#[test]
fn inspection_checks_types_and_does_not_execute_initialization() {
    let project = Project::new();
    let marker = format!("target/phase3-executed-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    assert!(!Path::new(&marker).exists());
    project.write("main.xcx", format!("store.write(\"{marker}\", \"executed\");\n@wait 60000;\n"));
    let checked = project.inspect("main.xcx").expect("inspect without execution");
    assert_eq!(checked.sources.len(), 1);
    assert_eq!(checked.sources[0].origin, SourceOrigin::Project);
    assert!(!Path::new(&marker).exists());
}

#[test]
fn relative_include_precedes_project_and_installation_libraries() {
    let project = Project::new();
    let library = Project::new();
    project.write("src/main.xcx", "include \"module.xcx\"; >! number;");
    project.write("src/module.xcx", "i: number = 1;");
    project.write("lib/module.xcx", "this must not be parsed");
    library.write("module.xcx", "this must not be parsed either");
    let checked = inspect_project(Path::new("src/main.xcx"), project.loader(Some(&library.0), &[], SourceLimits::default())).expect("inspect");
    assert_eq!(checked.sources.len(), 2);
    assert!(checked.includes[0].resolved_path.ends_with("src/module.xcx"));
}

#[test]
fn project_library_precedes_installation_library() {
    let project = Project::new();
    let library = Project::new();
    project.write("main.xcx", "include \"module.xcx\"; >! number;");
    project.write("lib/module.xcx", "i: number = 1;");
    library.write("module.xcx", "invalid source");
    let checked = inspect_project(Path::new("main.xcx"), project.loader(Some(&library.0), &[], SourceLimits::default())).expect("inspect");
    assert!(checked.includes[0].resolved_path.ends_with("lib/module.xcx"));
    assert_eq!(checked.includes[0].origin, SourceOrigin::Project);
}

#[test]
fn bundled_math_redirect_and_origin_are_preserved() {
    let project = Project::new();
    project.write("main.xcx", "include \"math.xcx\" as m; >! m.abs_i(-7);");
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("lib");
    let checked = inspect_project(Path::new("main.xcx"), project.loader(Some(&library), &[], SourceLimits::default())).expect("inspect math");
    assert!(checked.includes.iter().any(|edge| edge.spelling == "math.xcx" && edge.origin == SourceOrigin::Library));
    assert!(checked.sources.iter().any(|source| source.path.ends_with("mathlib/src/math.xcx")));
}

#[test]
fn repeated_nonaliased_include_is_expanded_once_and_both_edges_remain() {
    let project = Project::new();
    project.write("main.xcx", "include \"module.xcx\"; include \"module.xcx\"; >! number;");
    project.write("module.xcx", "i: number = 7;");
    let checked = project.inspect("main.xcx").expect("inspect");
    assert_eq!(checked.sources.len(), 2);
    assert_eq!(checked.includes.len(), 2);
    assert_eq!(checked.program.stmts.len(), 2);
    assert_eq!(checked.file_paths.len(), 2);
}

#[test]
fn aliased_includes_keep_distinct_spans_and_deduplicate_physical_source() {
    let project = Project::new();
    project.write("main.xcx", "include \"module.xcx\" as left; include \"module.xcx\" as right; >! left.number + right.number;");
    project.write("module.xcx", "i: number = 7;");
    let checked = project.inspect("main.xcx").expect("inspect");
    assert_eq!(checked.sources.len(), 2);
    assert_eq!(checked.includes.len(), 2);
    assert_eq!(checked.includes[0].to, checked.includes[1].to);
    assert_eq!(checked.file_paths.len(), 3);
    assert_ne!(checked.program.stmts[0].span.file, checked.program.stmts[1].span.file);
}

#[test]
fn hardlinked_sources_keep_both_selected_paths_and_one_physical_record() {
    let project = Project::new();
    project.write("main.xcx", "include \"one.xcx\" as left; include \"two.xcx\" as right; >! left.number + right.number;");
    let first = project.write("one.xcx", "i: number = 7;");
    fs::hard_link(first, project.0.join("two.xcx")).expect("hard link");
    let checked = project.inspect("main.xcx").expect("inspect");
    assert_eq!(checked.sources.len(), 2);
    assert_eq!(checked.includes[0].to, checked.includes[1].to);
    assert_ne!(checked.includes[0].resolved_path, checked.includes[1].resolved_path);
}

#[test]
fn nested_lexical_failure_has_the_included_file_id_and_no_literal() {
    let project = Project::new();
    project.write("main.xcx", "include \"one.xcx\";");
    project.write("one.xcx", "include \"two.xcx\";");
    project.write("two.xcx", "i: secret_value = 999999999999999999999999999999999999999999;");
    let error = failure(project.inspect("main.xcx"));
    assert!(error.diagnostics.iter().any(|diagnostic| diagnostic.span.file == 2 && diagnostic.message == "Source lexical validation failed"));
    assert!(error.file_paths[2].ends_with("two.xcx"));
    assert!(error.diagnostics.iter().all(|diagnostic| !diagnostic.message.contains("999999") && !diagnostic.message.contains("secret_value")));
}

#[test]
fn semantic_failure_is_collected_without_source_values() {
    let project = Project::new();
    project.write("main.xcx", "i: secret_name = \"credential-value\";");
    let error = failure(project.inspect("main.xcx"));
    assert!(!error.diagnostics.is_empty());
    assert!(error.diagnostics.iter().all(|diagnostic| diagnostic.message == "Source type validation failed"));
}

#[test]
fn collector_bounds_diagnostic_count_and_bytes() {
    let project = Project::new();
    project.write("main.xcx", "if (true) then end;\n".repeat(50));
    let limits = SourceLimits { diagnostics: 2, diagnostic_bytes: 64, ..SourceLimits::default() };
    let error = failure(inspect_project(Path::new("main.xcx"), project.loader(None, &[], limits)));
    assert!(error.truncated);
    assert!(error.diagnostics.len() <= 2);
    assert!(error.diagnostics.iter().map(|diagnostic| diagnostic.message.len()).sum::<usize>() <= 64);
}

#[test]
fn external_entry_and_parent_escape_are_rejected_before_decoding() {
    let project = Project::new();
    let outside = Project::new();
    let external = outside.write("external.xcx", [0xff]);
    let error = failure(inspect_project(&external, project.loader(None, &[], SourceLimits::default())));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::OutsideRoot);
    project.write("main.xcx", "include \"../outside.xcx\";");
    let error = failure(project.inspect("main.xcx"));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::OutsideRoot);
}

#[test]
fn internal_parent_traversal_is_allowed() {
    let project = Project::new();
    project.write("src/main.xcx", "include \"../shared/module.xcx\"; >! number;");
    project.write("shared/module.xcx", "i: number = 3;");
    let checked = project.inspect("src/main.xcx").expect("inspect");
    assert!(checked.includes[0].resolved_path.ends_with("shared/module.xcx"));
}

#[test]
fn excluded_candidate_never_falls_through_to_a_library() {
    let project = Project::new();
    let library = Project::new();
    project.write("main.xcx", "include \"private/module.xcx\";");
    project.write("private/module.xcx", [0xff]);
    library.write("private/module.xcx", "i: public_value = 1;");
    let loader = project.loader(Some(&library.0), &[PathBuf::from("private")], SourceLimits::default());
    let error = failure(inspect_project(Path::new("main.xcx"), loader));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Excluded);
}

#[test]
fn invalid_encoding_and_nonregular_inputs_fail_explicitly() {
    let project = Project::new();
    project.write("invalid.xcx", [0xff]);
    let error = failure(project.inspect("invalid.xcx"));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Encoding);
    fs::create_dir(project.0.join("directory.xcx")).expect("directory");
    let error = failure(project.inspect("directory.xcx"));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::NotRegular);
}

#[test]
fn missing_source_has_an_explicit_missing_category() {
    let project = Project::new();
    let error = failure(project.inspect("missing.xcx"));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Missing);
}

#[test]
fn file_limit_is_checked_before_decoding_an_additional_source() {
    let project = Project::new();
    project.write("main.xcx", "include \"invalid.xcx\";");
    project.write("invalid.xcx", [0xff]);
    let limits = SourceLimits { files: 1, ..SourceLimits::default() };
    let error = failure(inspect_project(Path::new("main.xcx"), project.loader(None, &[], limits)));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Limit);
}

#[test]
fn total_byte_limit_precedes_additional_source_decoding() {
    let project = Project::new();
    project.write("main.xcx", "include \"invalid.xcx\";");
    project.write("invalid.xcx", [0xff; 64]);
    let limits = SourceLimits { file_bytes: 64, total_bytes: 64, ..SourceLimits::default() };
    let error = failure(inspect_project(Path::new("main.xcx"), project.loader(None, &[], limits)));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Limit);
}

#[test]
fn alias_expanded_bytes_have_a_separate_limit() {
    let project = Project::new();
    project.write("main.xcx", "include \"module.xcx\" as left; include \"module.xcx\" as right;");
    project.write("module.xcx", format!("i: number = 7;{}", " ".repeat(100)));
    let limits = SourceLimits { file_bytes: 200, total_bytes: 1024, expanded_bytes: 200, ..SourceLimits::default() };
    let error = failure(inspect_project(Path::new("main.xcx"), project.loader(None, &[], limits)));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Limit);
}

#[test]
fn approvals_are_bound_to_the_scope_that_issued_them() {
    let project = Project::new();
    let other = Project::new();
    let path = project.write("source.xcx", [0xff]);
    let first = project.loader(None, &[], SourceLimits::default());
    let approved = first.probe(&path).expect("probe").expect("file");
    let mut second = other.loader(None, &[], SourceLimits::default());
    assert_eq!(second.read_source(approved).expect_err("foreign approval").kind, SourceErrorKind::OutsideRoot);
}

#[test]
fn byte_limits_apply_before_decoding() {
    let project = Project::new();
    project.write("invalid.xcx", [0xff; 33]);
    let limits = SourceLimits { file_bytes: 32, total_bytes: 64, ..SourceLimits::default() };
    let error = failure(inspect_project(Path::new("invalid.xcx"), project.loader(None, &[], limits)));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Limit);
}

#[test]
fn include_depth_and_alias_work_are_bounded_separately() {
    let project = Project::new();
    project.write("main.xcx", "include \"one.xcx\";");
    project.write("one.xcx", "include \"two.xcx\";");
    project.write("two.xcx", "i: number = 1;");
    let limits = SourceLimits { include_depth: 1, ..SourceLimits::default() };
    let error = failure(inspect_project(Path::new("main.xcx"), project.loader(None, &[], limits)));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Limit);
    let project = Project::new();
    project.write("main.xcx", "include \"module.xcx\" as left; include \"module.xcx\" as right;");
    project.write("module.xcx", "i: number = 7;");
    let limits = SourceLimits { include_expansions: 1, ..SourceLimits::default() };
    let error = failure(inspect_project(Path::new("main.xcx"), project.loader(None, &[], limits)));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Limit);
}

#[test]
fn include_cycles_are_reported_as_validation_failures() {
    let project = Project::new();
    project.write("main.xcx", "include \"one.xcx\";");
    project.write("one.xcx", "include \"main.xcx\";");
    let error = failure(project.inspect("main.xcx"));
    assert!(error.diagnostics.iter().any(|diagnostic| diagnostic.message == "Source include validation failed"));
}

#[test]
fn source_changes_are_detected_when_the_inventory_is_rechecked() {
    let project = Project::new();
    let path = project.write("main.xcx", "i: number = 1;");
    let mut loader = project.loader(None, &[], SourceLimits::default());
    let approved = loader.probe(&path).expect("probe").expect("file");
    loader.read_source(approved).expect("read");
    fs::write(&path, "i: number = 999;").expect("change owned fixture");
    assert_eq!(loader.verify_sources().expect_err("changed input").kind, SourceErrorKind::Changed);
}

#[test]
fn checked_sources_retain_their_file_identity_after_inspection() {
    let project = Project::new();
    project.write("main.xcx", "i: number = 1;");
    let checked = project.inspect("main.xcx").expect("inspect");
    let loader = project.loader(None, &[], SourceLimits::default());
    loader.verify_source(&checked.sources[0]).expect("verify retained identity");
    fs::write(project.0.join("main.xcx"), "i: number = 2;").expect("modify owned file");
    assert_eq!(loader.verify_source(&checked.sources[0]).expect_err("changed bytes").kind, SourceErrorKind::Changed);
}

#[test]
fn collecting_diagnostics_does_not_print_source_or_values() {
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--ignored", "--exact", "diagnostic_collection_subprocess", "--nocapture"])
        .output().expect("run collector fixture");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(!text.contains("credential-value"));
    assert!(!text.contains("secret_name"));
    assert!(!text.contains("ERROR:"));
}

#[test]
#[ignore = "subprocess fixture"]
fn diagnostic_collection_subprocess() {
    semantic_failure_is_collected_without_source_values();
    nested_lexical_failure_has_the_included_file_id_and_no_literal();
}

#[cfg(unix)]
#[test]
fn symlink_components_are_rejected_even_when_parent_traversal_cancels_them() {
    use std::os::unix::fs::symlink;
    let project = Project::new();
    let outside = Project::new();
    outside.write("secret.xcx", [0xff]);
    symlink(&outside.0, project.0.join("link")).expect("symlink");
    project.write("safe.xcx", "i: number = 1;");
    let loader = project.loader(None, &[], SourceLimits::default());
    match loader.probe(&project.0.join("link/../safe.xcx")) {
        Err(error) => assert_eq!(error.kind, SourceErrorKind::Link),
        Ok(_) => panic!("link was followed"),
    }
}

#[cfg(unix)]
#[test]
fn a_root_cannot_be_selected_through_a_symlink_ancestor() {
    use std::os::unix::fs::symlink;
    let project = Project::new();
    let outside = Project::new();
    fs::create_dir(outside.0.join("child")).expect("child root");
    symlink(&outside.0, project.0.join("link")).expect("symlink");
    let result = SourceLoader::scoped(&project.0.join("link/child"), None, &[], SourceLimits::default());
    match result { Err(error) => assert_eq!(error.kind, SourceErrorKind::Link), Ok(_) => panic!("linked root accepted") }
}

#[cfg(unix)]
#[test]
fn an_approved_handle_does_not_follow_a_replacement_symlink() {
    use std::os::unix::fs::symlink;
    let project = Project::new();
    let outside = Project::new();
    let path = project.write("main.xcx", "i: number = 1;");
    let secret = outside.write("secret.xcx", [0xff]);
    let mut loader = project.loader(None, &[], SourceLimits::default());
    let approved = loader.probe(&path).expect("probe").expect("file");
    fs::rename(&path, project.0.join("original.xcx")).expect("retain original");
    symlink(secret, &path).expect("replacement symlink");
    assert_eq!(loader.read_source(approved).expect("read approved object").text.as_ref(), "i: number = 1;");
    assert_eq!(loader.verify_sources().expect_err("replacement detected").kind, SourceErrorKind::Link);
}

#[cfg(unix)]
#[test]
fn fifo_is_rejected_without_waiting_for_a_writer() {
    use std::os::unix::ffi::OsStrExt;
    let project = Project::new();
    let path = project.0.join("pipe.xcx");
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("FIFO path");
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let error = failure(project.inspect("pipe.xcx"));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::NotRegular);
}

#[cfg(unix)]
#[test]
fn an_unreadable_selected_file_does_not_fall_through() {
    use std::os::unix::fs::PermissionsExt;
    assert_ne!(unsafe { libc::geteuid() }, 0, "run this native permission check as a non-root user");
    let project = Project::new();
    let library = Project::new();
    project.write("main.xcx", "include \"module.xcx\";");
    let denied = project.write("module.xcx", "i: number = 1;");
    library.write("module.xcx", "i: number = 2;");
    fs::set_permissions(&denied, fs::Permissions::from_mode(0)).expect("deny read");
    let error = failure(inspect_project(Path::new("main.xcx"), project.loader(Some(&library.0), &[], SourceLimits::default())));
    fs::set_permissions(&denied, fs::Permissions::from_mode(0o600)).expect("restore owned file");
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Io);
}

#[cfg(windows)]
#[test]
fn windows_junction_is_rejected_before_outside_contents_are_read() {
    let project = Project::new();
    let outside = Project::new();
    outside.write("secret.xcx", [0xff]);
    let link = project.0.join("junction");
    let output = Command::new("cmd").args(["/C", "mklink", "/J"])
        .arg(&link).arg(&outside.0).output().expect("create junction");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    project.write("main.xcx", "include \"junction/secret.xcx\";");
    let error = failure(project.inspect("main.xcx"));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Link);
    fs::create_dir(outside.0.join("child")).expect("child root");
    let root = SourceLoader::scoped(&link.join("child"), None, &[], SourceLimits::default());
    match root { Err(error) => assert_eq!(error.kind, SourceErrorKind::Link), Ok(_) => panic!("junction ancestor accepted") }
    fs::remove_dir(link).expect("remove owned junction");
    assert!(outside.0.join("secret.xcx").exists());
}

#[cfg(windows)]
#[test]
fn windows_excluded_directory_is_case_insensitive() {
    let project = Project::new();
    project.write("main.xcx", "include \"PRIVATE/secret.xcx\";");
    project.write("private/secret.xcx", [0xff]);
    let loader = project.loader(None, &[PathBuf::from("private")], SourceLimits::default());
    let error = failure(inspect_project(Path::new("main.xcx"), loader));
    assert_eq!(error.source_error.expect("source error").kind, SourceErrorKind::Excluded);
}
