use super::docker::{FileRecord, RenderedFiles};
use super::{DeployError, DeployErrorKind, DeploymentPlan, ExportKind};
use crate::frontend::source_loader::{ApprovedInput, SourceLoader};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, DirBuilder, Metadata, OpenOptions};
use rand::TryRngCore;
use same_file::Handle;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportResult { DryRun, Written, Identical }

fn conflict() -> DeployError { DeployError::new(DeployErrorKind::Conflict, "Deployment output contains changed, missing, extra or unrelated content") }

fn output_error(cause: io::Error) -> DeployError {
    DeployError::caused(DeployErrorKind::Io, "Deployment output operation failed", cause)
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        metadata.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    { metadata.file_type().is_symlink() }
}

fn metadata(directory: &Dir, name: &str) -> Result<Option<Metadata>, DeployError> {
    match directory.symlink_metadata(name) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(output_error(error)),
    }
}

fn root(loader: &SourceLoader, path: &Path) -> Result<Dir, DeployError> {
    match loader.probe_input(path, true)? {
        Some(ApprovedInput::Directory { directory, .. }) => Ok(directory),
        _ => Err(conflict()),
    }
}

fn identity(directory: &Dir) -> Result<Handle, DeployError> {
    Handle::from_file(directory.try_clone().map_err(output_error)?.into_std_file()).map_err(output_error)
}

fn make_directory(parent: &Dir, name: &str, mode: u32) -> io::Result<()> {
    let builder = DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use cap_std::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(mode);
        builder
    };
    #[cfg(not(unix))]
    { let _ = mode; }
    parent.create_dir_with(name, &builder)
}

struct CreatedParent { parent: Dir, name: String, relative: PathBuf }

fn parent_directory(root: &Dir, path: &str, create: bool, created: &mut Vec<CreatedParent>) -> Result<Option<Dir>, DeployError> {
    let mut current = root.try_clone().map_err(output_error)?;
    let mut relative = PathBuf::new();
    let Some((parents, _)) = path.rsplit_once('/') else { return Ok(Some(current)); };
    for name in parents.split('/') {
        relative.push(name);
        if metadata(&current, name)?.is_none() {
            if !create { return Ok(None); }
            let owned_parent = current.try_clone().map_err(output_error)?;
            match make_directory(&current, name, 0o755) {
                Ok(()) => created.push(CreatedParent { parent: owned_parent, name: name.to_string(), relative: relative.clone() }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(output_error(error)),
            }
        }
        let entry = metadata(&current, name)?.ok_or_else(conflict)?;
        if is_link(&entry) || !entry.is_dir() { return Err(conflict()); }
        current = current.open_dir_nofollow(name).map_err(output_error)?;
    }
    Ok(Some(current))
}

fn leaf(path: &str) -> Result<&str, DeployError> {
    path.rsplit('/').next().filter(|name| !name.is_empty()).ok_or_else(conflict)
}

fn open_file(directory: &Dir, name: &str) -> Result<cap_std::fs::File, DeployError> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    directory.open_with(name, &options).map_err(output_error)
}

fn verify_file(mut file: cap_std::fs::File, expected: &FileRecord) -> Result<(), DeployError> {
    let before = file.metadata().map_err(output_error)?;
    if !before.is_file() || Some(before.len()) != expected.bytes { return Err(conflict()); }
    let modified = before.modified().map_err(output_error)?;
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(output_error)?;
        if count == 0 { break; }
        bytes += count as u64;
        if bytes > before.len() { return Err(conflict()); }
        hash.update(&buffer[..count]);
    }
    let after = file.metadata().map_err(output_error)?;
    if bytes != before.len() || after.len() != before.len() || after.modified().map_err(output_error)? != modified
        || expected.sha256.as_deref() != Some(format!("{:x}", hash.finalize()).as_str())
    { return Err(conflict()); }
    Ok(())
}

fn verify_tree(directory: &Dir, prefix: &str, expected: &BTreeMap<String, FileRecord>, visited: &mut usize) -> Result<(), DeployError> {
    for entry in directory.entries().map_err(output_error)? {
        let entry = entry.map_err(output_error)?;
        let name = entry.file_name();
        let name = name.to_str().ok_or_else(conflict)?;
        let path = if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") };
        let expected_entry = expected.get(&path).ok_or_else(conflict)?;
        *visited += 1;
        if *visited > expected.len() { return Err(conflict()); }
        let metadata = directory.symlink_metadata(name).map_err(output_error)?;
        if is_link(&metadata) { return Err(conflict()); }
        match expected_entry.kind {
            ExportKind::Directory if metadata.is_dir() => {
                let child = directory.open_dir_nofollow(name).map_err(output_error)?;
                verify_tree(&child, &path, expected, visited)?;
            }
            ExportKind::File if metadata.is_file() => verify_file(open_file(directory, name)?, expected_entry)?,
            _ => return Err(conflict()),
        }
    }
    Ok(())
}

fn verify_bundle(directory: &Dir, rendered: &RenderedFiles) -> Result<(), DeployError> {
    let mut visited = 0;
    verify_tree(directory, "", &rendered.entries, &mut visited)?;
    if visited != rendered.entries.len() { return Err(conflict()); }
    Ok(())
}

fn existing(parent: &Dir, name: &str, rendered: &RenderedFiles) -> Result<bool, DeployError> {
    let Some(metadata) = metadata(parent, name)? else { return Ok(false); };
    if is_link(&metadata) || !metadata.is_dir() { return Err(conflict()); }
    let directory = parent.open_dir_nofollow(name).map_err(output_error)?;
    verify_bundle(&directory, rendered)?;
    Ok(true)
}

fn stage_prefix(plan: &DeploymentPlan) -> String {
    let digest = format!("{:x}", Sha256::digest(plan.output().as_str().as_bytes()));
    format!(".xcx-stage-{}-", &digest[..16])
}

fn check_staging(parent: &Dir, host_parent: &Path, prefix: &str) -> Result<(), DeployError> {
    for entry in parent.entries().map_err(output_error)? {
        let name = entry.map_err(output_error)?.file_name();
        if name.to_str().is_some_and(|name| name.starts_with(prefix)) {
            return Err(DeployError::new(DeployErrorKind::Conflict, "An unfinished or concurrent deployment staging directory exists; inspect it before retrying")
                .with_recovery_path(host_parent.join(name)));
        }
    }
    Ok(())
}

struct Staging {
    parent: Dir,
    name: String,
    path: PathBuf,
    directory: Option<Dir>,
    active: bool,
}

impl Staging {
    fn create(parent: &Dir, host_parent: &Path, prefix: &str) -> Result<Self, DeployError> {
        let owned_parent = parent.try_clone().map_err(output_error)?;
        for _ in 0..8 {
            let mut random = [0u8; 16];
            rand::rngs::OsRng.try_fill_bytes(&mut random)
                .map_err(|cause| DeployError::caused(DeployErrorKind::Io, "Deployment staging identity could not be generated", cause))?;
            let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            let name = format!("{prefix}{token}");
            match make_directory(parent, &name, 0o700) {
                Ok(()) => {
                    let mut staging = Self { parent: owned_parent,
                        path: host_parent.join(&name), name, directory: None, active: true };
                    staging.directory = Some(parent.open_dir_nofollow(&staging.name).map_err(output_error)?);
                    return Ok(staging);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(output_error(error)),
            }
        }
        Err(DeployError::new(DeployErrorKind::Conflict, "A unique deployment staging directory could not be created"))
    }

    fn directory(&self) -> Result<&Dir, DeployError> { self.directory.as_ref().ok_or_else(conflict) }

    fn cleanup(&mut self) -> io::Result<()> {
        if !self.active { return Ok(()); }
        self.active = false;
        if let Some(directory) = self.directory.take() { return directory.remove_open_dir_all(); }
        match self.parent.symlink_metadata(&self.name) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
            Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => {
                self.parent.open_dir_nofollow(&self.name)?.remove_open_dir_all()
            }
            Ok(_) => Err(io::Error::other("Owned deployment staging path changed its kind")),
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            eprintln!("Deployment staging requires manual cleanup at {:?}: {error}", self.path);
        }
    }
}

#[derive(Debug)]
struct CleanupFailure { original: DeployError, path: PathBuf, cleanup: io::Error }

impl fmt::Display for CleanupFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}; owned deployment path {:?} requires inspection: {}", self.original, self.path, self.cleanup)
    }
}

impl std::error::Error for CleanupFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> { Some(&self.original) }
}

fn cleanup_error(original: DeployError, path: PathBuf, cleanup: io::Error) -> DeployError {
    DeployError::caused(DeployErrorKind::Io, "Deployment failed and its owned path could not be cleaned",
        CleanupFailure { original, path: path.clone(), cleanup }).with_recovery_path(path)
}

fn create_file(directory: &Dir, name: &str) -> Result<cap_std::fs::File, DeployError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o644);
    }
    directory.open_with(name, &options).map_err(output_error)
}

fn populate(plan: &DeploymentPlan, rendered: &RenderedFiles, directory: &Dir) -> Result<(), DeployError> {
    for (path, record) in &rendered.entries {
        if record.kind == ExportKind::Directory {
            let parent = parent_directory(directory, path, false, &mut Vec::new())?.ok_or_else(conflict)?;
            make_directory(&parent, leaf(path)?, 0o755).map_err(output_error)?;
        }
    }
    let loader = plan.loader()?;
    for (path, bytes) in &rendered.files {
        let parent = parent_directory(directory, path, false, &mut Vec::new())?.ok_or_else(conflict)?;
        let mut file = create_file(&parent, leaf(path)?)?;
        file.write_all(bytes).map_err(output_error)?;
        file.sync_all().map_err(output_error)?;
    }
    for entry in plan.entries().iter().filter(|entry| entry.kind() == ExportKind::File) {
        let path = format!("build/app/{}", entry.path().as_str());
        let parent = parent_directory(directory, &path, false, &mut Vec::new())?.ok_or_else(conflict)?;
        let mut file = create_file(&parent, leaf(&path)?)?;
        entry.copy_to(&loader, &mut file)?;
        file.sync_all().map_err(output_error)?;
    }
    verify_bundle(directory, rendered)?;
    plan.verify_inputs()
}

fn confirm_parent(plan: &DeploymentPlan, expected: &Handle) -> Result<(), DeployError> {
    let loader = plan.loader()?;
    let root = root(&loader, plan.root())?;
    let parent = parent_directory(&root, plan.output().as_str(), false, &mut Vec::new())?.ok_or_else(conflict)?;
    if &identity(&parent)? != expected { return Err(conflict()); }
    Ok(())
}

pub(crate) fn export(plan: &DeploymentPlan, rendered: &RenderedFiles) -> Result<ExportResult, DeployError> {
    let loader = plan.loader()?;
    let root = root(&loader, plan.root())?;
    let output = plan.output().as_str();
    let target = leaf(output)?;
    let host_output = plan.output().host_path(plan.root());
    let host_parent = host_output.parent().ok_or_else(conflict)?;
    let prefix = stage_prefix(plan);
    let mut created = Vec::new();
    if let Some(parent) = parent_directory(&root, output, false, &mut created)? {
        check_staging(&parent, host_parent, &prefix)?;
        if existing(&parent, target, rendered)? {
            plan.verify_inputs()?;
            return Ok(if plan.dry_run() { ExportResult::DryRun } else { ExportResult::Identical });
        }
    }
    if plan.dry_run() { plan.verify_inputs()?; return Ok(ExportResult::DryRun); }
    let result = (|| {
        let parent = parent_directory(&root, output, true, &mut created)?.ok_or_else(conflict)?;
        let parent_identity = identity(&parent)?;
        if existing(&parent, target, rendered)? {
            plan.verify_inputs()?;
            return Ok(ExportResult::Identical);
        }
        let mut staging = Staging::create(&parent, host_parent, &prefix)?;
        let result = (|| {
            populate(plan, rendered, staging.directory()?)?;
            confirm_parent(plan, &parent_identity)?;
            staging.directory.take();
            match publish_new_directory(&parent, host_parent, &staging.name, target) {
                Ok(()) => { staging.active = false; Ok(ExportResult::Written) }
                Err(error) => {
                    if existing(&parent, target, rendered)? { plan.verify_inputs()?; Ok(ExportResult::Identical) }
                    else { Err(output_error(error)) }
                }
            }
        })();
        match (result, staging.cleanup()) {
            (result, Ok(())) => result,
            (Err(original), Err(error)) => Err(cleanup_error(original, staging.path.clone(), error)),
            (Ok(_), Err(error)) => Err(cleanup_error(output_error(io::Error::other("Redundant staging remains")), staging.path.clone(), error)),
        }
    })();
    if result.is_err() {
        for ancestor in created.into_iter().rev() {
            if let Err(error) = ancestor.parent.remove_dir(&ancestor.name) {
                if !matches!(error.kind(), io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound) {
                    return Err(cleanup_error(result.err().ok_or_else(conflict)?, plan.root().join(ancestor.relative), error));
                }
            }
        }
    }
    result
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn publish_new_directory(parent: &Dir, _: &Path, from: &str, to: &str) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::fd::AsRawFd;
    let from = CString::new(from).map_err(io::Error::other)?;
    let to = CString::new(to).map_err(io::Error::other)?;
    #[cfg(target_os = "linux")]
    let result = unsafe { libc::renameat2(parent.as_raw_fd(), from.as_ptr(), parent.as_raw_fd(), to.as_ptr(), libc::RENAME_NOREPLACE) };
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renameatx_np(parent.as_raw_fd(), from.as_ptr(), parent.as_raw_fd(), to.as_ptr(), libc::RENAME_EXCL) };
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(windows)]
fn publish_new_directory(_: &Dir, parent: &Path, from: &str, to: &str) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let from: Vec<u16> = parent.join(from).as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = parent.join(to).as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
    if result != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn publish_new_directory(_: &Dir, _: &Path, _: &str, _: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Exclusive deployment publication is unavailable on this host"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("xcx publication {} {}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }

        fn directory(&self) -> Dir { Dir::open_ambient_dir(&self.0, cap_std::ambient_authority()).unwrap() }
    }

    impl Drop for Fixture { fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); } }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn native_publication_never_replaces_an_existing_directory_or_file() {
        for target_is_file in [false, true] {
            let fixture = Fixture::new();
            fs::create_dir(fixture.0.join("staged")).unwrap();
            fs::write(fixture.0.join("staged/source"), "new").unwrap();
            if target_is_file { fs::write(fixture.0.join("target"), "keep").unwrap(); }
            else { fs::create_dir(fixture.0.join("target")).unwrap(); }
            assert!(publish_new_directory(&fixture.directory(), &fixture.0, "staged", "target").is_err());
            assert_eq!(fs::read_to_string(fixture.0.join("staged/source")).unwrap(), "new");
            if target_is_file { assert_eq!(fs::read_to_string(fixture.0.join("target")).unwrap(), "keep"); }
            else { assert_eq!(fs::read_dir(fixture.0.join("target")).unwrap().count(), 0); }
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn native_publication_moves_a_complete_directory() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.0.join("staged")).unwrap();
        fs::write(fixture.0.join("staged/source"), "complete").unwrap();
        publish_new_directory(&fixture.directory(), &fixture.0, "staged", "target").unwrap();
        assert!(!fixture.0.join("staged").exists());
        assert_eq!(fs::read_to_string(fixture.0.join("target/source")).unwrap(), "complete");
    }

    #[test]
    fn unwinding_removes_owned_staging_and_preserves_unrelated_content() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.0.join("unrelated")).unwrap();
        fs::write(fixture.0.join("unrelated/keep"), "keep").unwrap();
        let directory = fixture.directory();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let staging = Staging::create(&directory, &fixture.0, ".xcx-stage-test-").unwrap();
            let mut file = create_file(staging.directory().unwrap(), "partial").unwrap();
            file.write_all(b"partial").unwrap();
            panic!("Interrupt owned staging");
        }));
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
        assert_eq!(fs::read_to_string(fixture.0.join("unrelated/keep")).unwrap(), "keep");
    }

    #[test]
    fn a_copy_failure_cleans_staging_and_new_empty_parents() {
        let fixture = Fixture::new();
        let source = "fiber h(json: r -> json) { yield net.respond(200, <<< {} >>>); return <<< {} >>>; }\nserve: a {host=\"0.0.0.0\",port=8080,routes=[\"*\" :: h]}\n";
        fs::write(fixture.0.join("app.xcx"), source).unwrap();
        let args: Vec<_> = ["docker", "app.xcx", "--name", "test", "--runtime-image",
            "xcx-runtime@sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0"]
            .into_iter().map(std::ffi::OsString::from).collect();
        let super::super::Preparation::Planned(plan) = super::super::prepare(&args, &fixture.0, None).unwrap() else { panic!("Expected a plan"); };
        let rendered = super::super::docker::render(&plan).unwrap();
        fs::write(fixture.0.join("app.xcx"), format!("\n{source}")).unwrap();
        assert_eq!(export(&plan, &rendered).unwrap_err().kind(), DeployErrorKind::Changed);
        assert!(!fixture.0.join("deploy").exists());
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
    }
}
