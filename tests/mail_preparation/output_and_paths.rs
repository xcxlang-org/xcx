use super::*;

#[test]
fn dry_run_publishes_only_complete_bytes_and_releases_job_resources() {
    let directory = ArtifactDirectory::new("mail_m3a_publish");
    let files = files(&directory);
    let resources = MailResources::default();
    let fields = Fields::new();
    let prepared = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    let bytes = prepared.bytes().to_vec();
    let file_id = prepared.file_id().to_owned();
    let message_id = prepared.message_id().to_owned();
    let receipt = dry_run::publish(prepared, &files).unwrap();
    assert_eq!(receipt.accepted, 0);
    assert!(receipt.dry_run);
    assert_eq!(receipt.message_id, message_id);
    assert_eq!(std::fs::read(directory.join("mail_outbox").join(format!("{file_id}.eml"))).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(directory.join("mail_outbox")).unwrap().count(), 1);
    assert_eq!(resources.usage(), Usage::default());
    let receipt = dry_run::run(&config(), &fields.view(), &files, &resources).unwrap();
    assert_ne!(receipt.message_id, message_id);
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[test]
fn publication_collisions_preserve_existing_targets_and_remove_owned_staging() {
    let directory = ArtifactDirectory::new("mail_m3a_collision");
    let files = files(&directory);
    let outbox = files.open_outbox().unwrap();
    outbox.write("existing.eml", b"preserve me").unwrap();
    let mut output = StagedOutput::create(&outbox).unwrap();
    output.write(b"new complete message").unwrap();
    assert_eq!(output.finish(&outbox, "existing"), Err(PreparationError::Output));
    assert_eq!(outbox.read("existing.eml").unwrap(), b"preserve me");
    assert_eq!(outbox.entries().unwrap().count(), 1);
    outbox.create_dir("directory.eml").unwrap();
    let mut output = StagedOutput::create(&outbox).unwrap();
    output.write(b"new complete message").unwrap();
    assert_eq!(output.finish(&outbox, "directory"), Err(PreparationError::Output));
    assert!(outbox.is_dir("directory.eml"));
    assert_eq!(outbox.entries().unwrap().count(), 2);
    directory.complete();
}

#[test]
fn abort_cleans_partial_output_and_preserves_unrecognized_content() {
    let directory = ArtifactDirectory::new("mail_m3a_abort");
    let files = files(&directory);
    let outbox = files.open_outbox().unwrap();
    let mut output = StagedOutput::create(&outbox).unwrap();
    output.write(b"partial").unwrap();
    output.abort().unwrap();
    assert_eq!(outbox.entries().unwrap().count(), 0);
    let mut output = StagedOutput::create(&outbox).unwrap();
    output.write(b"owned partial").unwrap();
    let name = outbox.entries().unwrap().next().unwrap().unwrap().file_name();
    let staging = outbox.open_dir(&name).unwrap();
    staging.write("foreign", b"preserve foreign bytes").unwrap();
    assert_eq!(output.abort(), Err(PreparationError::Output));
    assert_eq!(staging.read("foreign").unwrap(), b"preserve foreign bytes");
    assert!(!staging.exists("message"));
    directory.complete();
}

#[test]
fn unsafe_paths_and_non_regular_attachments_fail_without_reading_outside_data() {
    let directory = ArtifactDirectory::new("mail_m3a_paths");
    let files = files(&directory);
    for path in ["../secret", "C:\\secret", "\\\\server\\share\\file", "/secret", "a/../../secret", "a\\..\\secret", "file:stream", "CON", "NUL.txt"] {
        assert!(matches!(files.open_attachment(path), Err(PreparationError::PathViolation)), "{path}");
    }
    assert!(matches!(files.open_attachment("missing"), Err(PreparationError::AttachmentIo)));
    std::fs::create_dir(directory.join("folder")).unwrap();
    assert!(matches!(files.open_attachment("folder"), Err(PreparationError::AttachmentIo)));
    std::fs::write(directory.join("abé"), [0x89]).unwrap();
    assert!(files.open_attachment("abé").is_ok());
    directory.complete();
}

#[test]
fn output_failures_and_invalid_identifiers_cannot_report_success() {
    let directory = ArtifactDirectory::new("mail_m3a_output_failure");
    let files = files(&directory);
    std::fs::write(directory.join("mail_outbox"), b"not a directory").unwrap();
    assert!(matches!(files.open_outbox(), Err(PreparationError::Output)));
    std::fs::remove_file(directory.join("mail_outbox")).unwrap();
    let outbox = files.open_outbox().unwrap();
    let mut output = StagedOutput::create(&outbox).unwrap();
    output.write(b"partial").unwrap();
    assert_eq!(output.finish(&outbox, "../unsafe"), Err(PreparationError::PathViolation));
    assert_eq!(outbox.entries().unwrap().count(), 0);
    let mut real = config();
    real.dry_run = false;
    let resources = MailResources::default();
    let fields = Fields::new();
    let prepared = prepare(&real, &fields.view(), &files, &resources).unwrap();
    assert!(dry_run::publish(prepared, &files).is_err());
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[cfg(windows)]
#[test]
fn windows_junctions_are_rejected_for_attachments_and_the_outbox() {
    use std::os::windows::process::CommandExt;
    let directory = ArtifactDirectory::new("mail_m3a_junction");
    let outside = ArtifactDirectory::new("mail_m3a_outside");
    std::fs::write(outside.join("secret.bin"), b"outside bytes").unwrap();
    let files = files(&directory);
    for name in ["linked", "mail_outbox"] {
        let result = std::process::Command::new("cmd").args(["/C", "mklink", "/J"])
            .arg(directory.join(name).components().collect::<std::path::PathBuf>())
            .arg(outside.components().collect::<std::path::PathBuf>()).creation_flags(0x08000000).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        if name == "linked" {
            assert!(matches!(files.open_attachment("linked/secret.bin"), Err(PreparationError::PathViolation)));
        } else { assert!(matches!(files.open_outbox(), Err(PreparationError::PathViolation))); }
        std::fs::remove_dir(directory.join(name)).unwrap();
    }
    assert_eq!(std::fs::read(outside.join("secret.bin")).unwrap(), b"outside bytes");
    outside.complete();
    directory.complete();
}

#[cfg(unix)]
#[test]
fn unix_symlinks_are_rejected_for_attachments_and_the_outbox() {
    let directory = ArtifactDirectory::new("mail_m3a_symlink");
    let outside = ArtifactDirectory::new("mail_m3a_outside");
    std::fs::write(outside.join("secret.bin"), b"outside bytes").unwrap();
    let files = files(&directory);
    std::os::unix::fs::symlink(outside.as_ref(), directory.join("linked")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.bin"), directory.join("linked.bin")).unwrap();
    std::os::unix::fs::symlink(outside.as_ref(), directory.join("mail_outbox")).unwrap();
    for path in ["linked/secret.bin", "linked.bin"] {
        assert!(matches!(files.open_attachment(path), Err(PreparationError::PathViolation)));
    }
    assert!(matches!(files.open_outbox(), Err(PreparationError::PathViolation)));
    assert_eq!(std::fs::read(outside.join("secret.bin")).unwrap(), b"outside bytes");
    outside.complete();
    directory.complete();
}
