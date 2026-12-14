use std::panic::{AssertUnwindSafe, catch_unwind};

pub mod common;

use common::artifacts::ArtifactDirectory;

#[test]
fn completed_artifacts_are_removed_after_validation() {
    let path;
    {
        let directory = ArtifactDirectory::new("lifecycle_success");
        path = directory.to_path_buf();
        std::fs::write(directory.join("marker.log"), "validated").unwrap();
        assert_eq!(std::fs::read_to_string(directory.join("marker.log")).unwrap(), "validated");
        directory.complete();
        assert!(path.exists());
    }
    assert!(!path.exists());
}

#[test]
fn incomplete_artifacts_are_retained_for_diagnosis() {
    let path;
    {
        let directory = ArtifactDirectory::new("lifecycle_incomplete");
        path = directory.to_path_buf();
        std::fs::write(directory.join("stderr.log"), "failure evidence").unwrap();
    }
    assert_eq!(std::fs::read_to_string(path.join("stderr.log")).unwrap(), "failure evidence");
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn unwinding_keeps_artifacts_even_after_completion_was_marked() {
    let directory = ArtifactDirectory::new("lifecycle_unwind");
    let path = directory.to_path_buf();
    std::fs::write(directory.join("stderr.log"), "assertion evidence").unwrap();
    let failure = catch_unwind(AssertUnwindSafe(move || {
        directory.complete();
        panic!("simulated assertion failure");
    }));
    assert!(failure.is_err());
    assert_eq!(std::fs::read_to_string(path.join("stderr.log")).unwrap(), "assertion evidence");
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn suite_names_cannot_escape_the_artifact_root() {
    assert!(catch_unwind(|| ArtifactDirectory::new("../outside")).is_err());
}
