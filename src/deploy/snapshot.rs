use super::{DeployError, DeployErrorKind};
use crate::frontend::parser::expander::include_candidates;
use crate::frontend::project::CheckedProject;
use crate::frontend::source_loader::{ApprovedInput, SourceFile, SourceLoader, SourceOrigin};
use cap_std::fs::Dir;
use caseless::Caseless;
use same_file::Handle;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use unicode_normalization::UnicodeNormalization;

const MAX_ENTRIES: usize = 10000;
const MAX_DEPTH: usize = 64;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ExportPath(String);

impl ExportPath {
    pub fn as_str(&self) -> &str { &self.0 }

    pub(crate) fn from_path(path: &Path) -> Result<Self, DeployError> {
        let mut parts = Vec::new();
        for part in path.components() {
            match part {
                Component::CurDir => {},
                Component::Normal(name) => {
                    let name = name.to_str().ok_or_else(|| invalid("Export paths require UTF-8 names"))?;
                    let folded = collision_key(name);
                    let stem = folded.split('.').next().unwrap_or("");
                    if name.is_empty() || name.len() > 255 || name.ends_with(['.', ' '])
                        || name.chars().any(|ch| ch.is_control() || "<>:\"\\|?*".contains(ch))
                        || matches!(folded.as_str(), ".git" | ".pax_config" | ".env" | ".ssh" | ".aws" | ".azure" | ".gnupg")
                        || folded.starts_with(".env.") || folded.starts_with(".xcx-stage-")
                        || matches!(stem, "con" | "prn" | "aux" | "nul" | "clock$")
                        || ((stem.starts_with("com") || stem.starts_with("lpt")) && stem.len() == 4
                            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
                    { return Err(invalid("Nonportable or reserved export path")); }
                    parts.push(name);
                }
                _ => return Err(invalid("Expected a relative path without parent traversal")),
            }
        }
        let result = parts.join("/");
        if parts.is_empty() || parts.len() > MAX_DEPTH || result.len() > 4096 { return Err(invalid("Export path capacity exceeded")); }
        Ok(Self(result))
    }

    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        let left = collision_key(&self.0);
        let right = collision_key(&other.0);
        left == right || left.strip_prefix(&right).is_some_and(|suffix| suffix.starts_with('/'))
            || right.strip_prefix(&left).is_some_and(|suffix| suffix.starts_with('/'))
    }

    pub(crate) fn host_path(&self, root: &Path) -> PathBuf {
        self.0.split('/').fold(root.to_path_buf(), |path, part| path.join(part))
    }
}

pub(crate) fn collision_key(value: &str) -> String {
    value.chars().nfkd().default_case_fold().nfkd().collect()
}

fn invalid(message: &'static str) -> DeployError { DeployError::new(DeployErrorKind::Arguments, message) }
fn conflict(message: &'static str) -> DeployError { DeployError::new(DeployErrorKind::Conflict, message) }
fn changed() -> DeployError { DeployError::new(DeployErrorKind::Changed, "Deployment input changed during planning") }
fn limit() -> DeployError { DeployError::new(DeployErrorKind::Limit, "Deployment inventory limit exceeded") }

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportKind { File, Directory }

enum Input {
    Source(SourceFile),
    Asset { path: PathBuf, identity: Arc<Handle> },
    Directory { path: PathBuf, identity: Arc<Handle>, children: Vec<OsString> },
}

pub struct ExportEntry {
    path: ExportPath,
    kind: ExportKind,
    bytes: u64,
    sha256: Option<String>,
    inputs: Vec<Input>,
}

impl ExportEntry {
    pub fn path(&self) -> &ExportPath { &self.path }
    pub fn kind(&self) -> ExportKind { self.kind }
    pub fn bytes(&self) -> u64 { self.bytes }
    pub fn sha256(&self) -> Option<&str> { self.sha256.as_deref() }

    pub(crate) fn copy_to(&self, loader: &SourceLoader, destination: &mut dyn Write) -> Result<(), DeployError> {
        for input in &self.inputs {
            match input {
                Input::Source(source) => {
                    loader.verify_source(source)?;
                    destination.write_all(source.text.as_bytes()).map_err(DeployError::io)?;
                    return Ok(());
                }
                Input::Asset { path, identity } => {
                    let approved = loader.probe(path)?.ok_or_else(changed)?;
                    let current = Handle::from_file(loader.open_approved(approved)?).map_err(DeployError::io)?;
                    if &current != &**identity { return Err(changed()); }
                    let (_, bytes, sha256) = transfer_file(current, self.bytes, Some(destination))?;
                    if bytes != self.bytes || Some(&sha256) != self.sha256.as_ref() { return Err(changed()); }
                    return Ok(());
                }
                Input::Directory { .. } => {},
            }
        }
        Err(invalid("Exported file has no approved input"))
    }
}

pub(crate) struct SnapshotPlan { pub entries: Vec<ExportEntry> }

struct Builder {
    entries: BTreeMap<ExportPath, ExportEntry>,
    namespace: BTreeMap<String, (String, ExportKind)>,
    bytes: u64,
    visited: usize,
}

impl Builder {
    fn insert(&mut self, entry: ExportEntry) -> Result<(), DeployError> {
        let parts: Vec<_> = entry.path.0.split('/').collect();
        let mut prefix = String::new();
        for (index, part) in parts.iter().enumerate() {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(part);
            let kind = if index + 1 == parts.len() { entry.kind } else { ExportKind::Directory };
            let key = collision_key(&prefix);
            if let Some((existing, existing_kind)) = self.namespace.get(&key) {
                if existing != &prefix || *existing_kind != kind {
                    return Err(conflict("Export paths collide by case, Unicode normalization or file/directory kind"));
                }
            } else {
                if self.namespace.len() >= MAX_ENTRIES { return Err(limit()); }
                self.namespace.insert(key, (prefix.clone(), kind));
                if kind == ExportKind::Directory {
                    let path = ExportPath(prefix.clone());
                    self.entries.insert(path.clone(), ExportEntry { path, kind, bytes: 0, sha256: None, inputs: Vec::new() });
                }
            }
        }
        if let Some(existing) = self.entries.get_mut(&entry.path) {
            if existing.kind != entry.kind || existing.sha256 != entry.sha256 {
                return Err(conflict("Different deployment inputs map to the same export path"));
            }
            existing.inputs.extend(entry.inputs);
            return Ok(());
        } else {
            if entry.bytes > MAX_TOTAL_BYTES.saturating_sub(self.bytes) { return Err(limit()); }
            self.bytes += entry.bytes;
        }
        self.entries.insert(entry.path.clone(), entry);
        Ok(())
    }

    fn asset(&mut self, path: &Path, loader: &SourceLoader) -> Result<(), DeployError> {
        let root = loader.project_root().ok_or_else(|| invalid("Scoped project root is required"))?;
        let relative = path.strip_prefix(root).map_err(|_| invalid("Asset is outside the application root"))?;
        let export = ExportPath::from_path(relative)?;
        let admitted = loader.probe_input(path, true)?.ok_or_else(|| DeployError::new(DeployErrorKind::Missing, "Declared asset does not exist"))?;
        match admitted {
            ApprovedInput::File(file) => {
                if file.origin() != SourceOrigin::Project { return Err(invalid("Assets must belong to the application root")); }
                let path = file.path().to_path_buf();
                let handle = Handle::from_file(loader.open_approved(file)?).map_err(DeployError::io)?;
                let budget = if self.entries.contains_key(&export) { MAX_FILE_BYTES }
                    else { MAX_TOTAL_BYTES.saturating_sub(self.bytes).min(MAX_FILE_BYTES) };
                let (handle, bytes, sha256) = hash_file(handle, budget)?;
                self.insert(ExportEntry { path: export, kind: ExportKind::File, bytes,
                    sha256: Some(sha256), inputs: vec![Input::Asset { path, identity: Arc::new(handle) }] })?;
            }
            ApprovedInput::Directory { path, directory, origin } => {
                if origin != SourceOrigin::Project { return Err(invalid("Assets must belong to the application root")); }
                let children = directory_names(&directory, MAX_ENTRIES.saturating_sub(self.visited))?;
                self.visited += children.len();
                let identity = Handle::from_file(directory.try_clone().map_err(DeployError::io)?.into_std_file()).map_err(DeployError::io)?;
                self.insert(ExportEntry { path: export, kind: ExportKind::Directory, bytes: 0, sha256: None,
                    inputs: vec![Input::Directory { path: path.clone(), identity: Arc::new(identity), children: children.clone() }] })?;
                for name in children { self.asset(&path.join(name), loader)?; }
            }
        }
        Ok(())
    }
}

fn directory_names(directory: &Dir, remaining: usize) -> Result<Vec<OsString>, DeployError> {
    let mut names = Vec::new();
    for entry in directory.entries().map_err(DeployError::io)? {
        let name = entry.map_err(DeployError::io)?.file_name();
        ExportPath::from_path(Path::new(&name))?;
        if names.len() >= remaining { return Err(limit()); }
        names.push(name);
    }
    names.sort();
    Ok(names)
}

fn hash_file(identity: Handle, budget: u64) -> Result<(Handle, u64, String), DeployError> {
    transfer_file(identity, budget, None)
}

fn transfer_file(mut identity: Handle, budget: u64, mut destination: Option<&mut dyn Write>) -> Result<(Handle, u64, String), DeployError> {
    let before = identity.as_file().metadata().map_err(DeployError::io)?;
    if !before.is_file() { return Err(invalid("Asset must be a regular file")); }
    if before.len() > budget { return Err(limit()); }
    let modified = before.modified().map_err(DeployError::io)?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = identity.as_file_mut().read(&mut buffer).map_err(DeployError::io)?;
        if count == 0 { break; }
        bytes += count as u64;
        if bytes > budget { return Err(limit()); }
        hash.update(&buffer[..count]);
        if let Some(destination) = destination.as_deref_mut() {
            destination.write_all(&buffer[..count]).map_err(DeployError::io)?;
        }
    }
    let after = identity.as_file().metadata().map_err(DeployError::io)?;
    if bytes != before.len() || after.len() != before.len() || after.modified().map_err(DeployError::io)? != modified {
        return Err(changed());
    }
    let digest = hash.finalize();
    identity.as_file_mut().seek(SeekFrom::Start(0)).map_err(DeployError::io)?;
    let mut verify = Sha256::new();
    let mut verified = 0;
    loop {
        let count = identity.as_file_mut().read(&mut buffer).map_err(DeployError::io)?;
        if count == 0 { break; }
        verified += count as u64;
        if verified > bytes { return Err(changed()); }
        verify.update(&buffer[..count]);
    }
    if verified != bytes || verify.finalize() != digest {
        return Err(changed());
    }
    Ok((identity, bytes, format!("{:x}", digest)))
}

fn source_path(path: &Path, origin: SourceOrigin, root: &Path, library: Option<&Path>) -> Result<ExportPath, DeployError> {
    let relative = match origin {
        SourceOrigin::Project => path.strip_prefix(root).map_err(|_| invalid("Source is outside the application root"))?.to_path_buf(),
        SourceOrigin::Library => Path::new("lib").join(path.strip_prefix(library.ok_or_else(|| invalid("Bundled library root is unavailable"))?)
            .map_err(|_| invalid("Source is outside the bundled library root"))?),
        SourceOrigin::Unrestricted => return Err(invalid("Unrestricted source records cannot be exported")),
    };
    ExportPath::from_path(&relative)
}

fn normalize_include(path: &Path) -> Result<ExportPath, DeployError> {
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {},
            Component::Normal(name) => relative.push(name),
            Component::ParentDir if relative.pop() => {},
            _ => return Err(invalid("Include cannot be relocated within the application snapshot")),
        }
    }
    ExportPath::from_path(&relative)
}

pub(crate) fn build(project: &CheckedProject, assets: &[ExportPath], loader: &SourceLoader) -> Result<SnapshotPlan, DeployError> {
    let root = loader.project_root().ok_or_else(|| invalid("Scoped project root is required"))?;
    let library = loader.library_root();
    let mut builder = Builder { entries: BTreeMap::new(), namespace: BTreeMap::new(), bytes: 0, visited: 0 };
    let mut paths = HashMap::new();
    let selections = project.sources.iter().map(|source| (source.id, &source.path, source.origin))
        .chain(project.includes.iter().map(|edge| (edge.to, &edge.resolved_path, edge.origin)));
    for (id, path, origin) in selections {
        let mut source = project.sources.get(id).ok_or_else(changed)?.clone();
        source.path = path.clone();
        source.origin = origin;
        let export = source_path(path, origin, root, library)?;
        paths.insert(path.clone(), export.clone());
        let sha256 = format!("{:x}", Sha256::digest(source.text.as_bytes()));
        builder.insert(ExportEntry { path: export, kind: ExportKind::File,
            bytes: source.text.len() as u64, sha256: Some(sha256), inputs: vec![Input::Source(source)] })?;
    }
    for asset in assets {
        if builder.visited >= MAX_ENTRIES { return Err(limit()); }
        builder.visited += 1;
        builder.asset(&asset.host_path(root), loader)?;
    }
    for edge in &project.includes {
        if edge.spelling.contains('\\') || Path::new(&edge.spelling).is_absolute() || edge.spelling.contains(':') {
            return Err(invalid("Include spelling is not portable to the Linux snapshot"));
        }
        let including = project.file_paths.get(edge.span.file).and_then(|path| paths.get(path)).ok_or_else(changed)?;
        let expected = paths.get(&edge.resolved_path).ok_or_else(changed)?;
        let parent = Path::new(including.as_str()).parent().ok_or_else(changed)?;
        let mut selected = None;
        for candidate in include_candidates(&edge.spelling, parent, &[PathBuf::from("lib")]) {
            let candidate = normalize_include(&candidate)?;
            if let Some(entry) = builder.entries.get(&candidate) {
                if entry.kind != ExportKind::File { return Err(conflict("Relocated include selects a directory")); }
                selected = Some(candidate);
                break;
            }
        }
        if selected.as_ref() != Some(expected) {
            return Err(conflict("Include selection changes in the exported Linux layout"));
        }
    }
    let snapshot = SnapshotPlan { entries: builder.entries.into_values().collect() };
    snapshot.verify(loader)?;
    Ok(snapshot)
}

impl SnapshotPlan {
    pub fn verify(&self, loader: &SourceLoader) -> Result<(), DeployError> {
        for entry in &self.entries {
            for input in &entry.inputs {
                match input {
                    Input::Source(source) => loader.verify_source(source)?,
                    Input::Asset { path, identity } => {
                        let approved = loader.probe(path)?.ok_or_else(changed)?;
                        let handle = Handle::from_file(loader.open_approved(approved)?).map_err(DeployError::io)?;
                        if &handle != &**identity { return Err(changed()); }
                        let (_, bytes, sha256) = hash_file(handle, MAX_FILE_BYTES)?;
                        if bytes != entry.bytes || Some(&sha256) != entry.sha256.as_ref() { return Err(changed()); }
                    }
                    Input::Directory { path, identity, children } => {
                        let Some(ApprovedInput::Directory { directory, .. }) = loader.probe_input(path, true)? else { return Err(changed()); };
                        let current = Handle::from_file(directory.try_clone().map_err(DeployError::io)?.into_std_file()).map_err(DeployError::io)?;
                        if &current != &**identity || directory_names(&directory, MAX_ENTRIES)? != *children { return Err(changed()); }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct ChangingWriter { path: PathBuf, changed: bool, written: Vec<u8> }

    impl Write for ChangingWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.written.extend_from_slice(bytes);
            if !self.changed {
                fs::write(&self.path, vec![2u8; 200000])?;
                self.changed = true;
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    #[test]
    fn streaming_rejects_an_asset_changed_during_copy() {
        let root = std::env::temp_dir().join(format!("xcx streaming {} {}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        let path = root.join("asset.bin");
        fs::write(&path, vec![1u8; 200000]).unwrap();
        let identity = Handle::from_file(fs::File::open(&path).unwrap()).unwrap();
        let mut writer = ChangingWriter { path: path.clone(), changed: false, written: Vec::new() };
        let result = transfer_file(identity, 200000, Some(&mut writer));
        assert_eq!(result.unwrap_err().kind(), DeployErrorKind::Changed);
        assert!(writer.changed);
        fs::remove_dir_all(root).unwrap();
    }
}
