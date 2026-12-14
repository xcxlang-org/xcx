use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use same_file::Handle;
use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceOrigin { Project, Library, Unrestricted }

#[derive(Clone, Copy, Debug)]
pub struct SourceLimits {
    pub file_bytes: u64,
    pub total_bytes: u64,
    pub files: usize,
    pub include_depth: usize,
    pub include_expansions: usize,
    pub expanded_bytes: u64,
    pub diagnostics: usize,
    pub diagnostic_bytes: usize,
}

impl Default for SourceLimits {
    fn default() -> Self {
        Self {
            file_bytes: 2 * 1024 * 1024, total_bytes: 32 * 1024 * 1024,
            files: 512, include_depth: 64, include_expansions: 2048,
            expanded_bytes: 64 * 1024 * 1024, diagnostics: 100,
            diagnostic_bytes: 64 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceErrorKind {
    OutsideRoot, Excluded, Link, NotRegular, Missing, Encoding, Changed, Limit, Io,
}

#[derive(Debug)]
pub struct SourceError {
    pub kind: SourceErrorKind,
    pub path: PathBuf,
    cause: Option<io::Error>,
}

impl SourceError {
    pub(crate) fn new(kind: SourceErrorKind, path: &Path) -> Self {
        Self { kind, path: path.to_path_buf(), cause: None }
    }

    fn io(path: &Path, cause: io::Error) -> Self {
        Self { kind: SourceErrorKind::Io, path: path.to_path_buf(), cause: Some(cause) }
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.kind {
            SourceErrorKind::OutsideRoot => "Source path is outside the approved roots",
            SourceErrorKind::Excluded => "Source path is excluded from inspection",
            SourceErrorKind::Link => "Source links and reparse points are not allowed",
            SourceErrorKind::NotRegular => "Source input is not a regular file",
            SourceErrorKind::Missing => "Source input was not found",
            SourceErrorKind::Encoding => "Source input is not valid UTF-8",
            SourceErrorKind::Changed => "Source input changed during inspection",
            SourceErrorKind::Limit => "Source inspection limit exceeded",
            SourceErrorKind::Io => "Source input could not be accessed",
        })
    }
}

impl std::error::Error for SourceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause.as_ref().map(|error| error as _)
    }
}

#[derive(Clone, Debug)]
pub struct SourceFile {
    pub id: usize,
    pub path: PathBuf,
    pub origin: SourceOrigin,
    pub text: Arc<str>,
    identity: Option<Arc<Handle>>,
}

#[derive(Clone, Debug)]
pub struct IncludeEdge {
    pub from: usize,
    pub to: usize,
    pub spelling: String,
    pub resolved_path: PathBuf,
    pub origin: SourceOrigin,
    pub span: crate::error::Span,
}

pub struct ApprovedSource {
    pub(crate) path: PathBuf,
    origin: SourceOrigin,
    file: Option<File>,
    snapshot: Option<(u64, SystemTime)>,
    authority: Option<Arc<()>>,
}

impl ApprovedSource {
    pub fn path(&self) -> &Path { &self.path }
    pub fn origin(&self) -> SourceOrigin { self.origin }
}

pub(crate) enum ApprovedInput {
    File(ApprovedSource),
    Directory { path: PathBuf, directory: Dir, origin: SourceOrigin },
}

struct SourceRoot { path: PathBuf, directory: Dir, origin: SourceOrigin }

struct Scope {
    roots: Vec<SourceRoot>,
    excluded: Vec<PathBuf>,
    limits: SourceLimits,
    bytes: u64,
    expansions: usize,
    expanded_bytes: u64,
    identities: HashMap<Arc<Handle>, usize>,
    authority: Arc<()>,
}

pub struct SourceLoader {
    scope: Option<Scope>,
    sources: Vec<SourceFile>,
    includes: Vec<IncludeEdge>,
}

impl SourceLoader {
    pub fn unrestricted() -> Self {
        Self { scope: None, sources: Vec::new(), includes: Vec::new() }
    }

    pub fn scoped(project: &Path, library: Option<&Path>, excluded: &[PathBuf], limits: SourceLimits) -> Result<Self, SourceError> {
        if limits.file_bytes == 0 || limits.total_bytes < limits.file_bytes
            || limits.files == 0 || limits.include_depth == 0 || limits.include_expansions == 0
            || limits.expanded_bytes < limits.file_bytes || limits.diagnostics == 0
            || limits.diagnostic_bytes < 64 || limits.file_bytes >= usize::MAX as u64
        {
            return Err(SourceError::new(SourceErrorKind::Limit, project));
        }
        let project = SourceRoot::open(project, SourceOrigin::Project)?;
        let mut exclusions = Vec::new();
        for path in excluded {
            let relative = if path.is_absolute() {
                path.strip_prefix(&project.path).map_err(|_| SourceError::new(SourceErrorKind::OutsideRoot, path))?
            } else { path.as_path() };
            if relative.components().any(|part| !matches!(part, Component::Normal(_) | Component::CurDir)) {
                return Err(SourceError::new(SourceErrorKind::OutsideRoot, path));
            }
            exclusions.push(project.path.join(relative));
        }
        let mut roots = vec![project];
        if let Some(library) = library {
            let library = SourceRoot::open(library, SourceOrigin::Library)?;
            if library.path == roots[0].path {
                return Err(SourceError::new(SourceErrorKind::OutsideRoot, &library.path));
            }
            roots.push(library);
        }
        roots.sort_by_key(|root| std::cmp::Reverse(root.path.components().count()));
        Ok(Self {
            scope: Some(Scope { roots, excluded: exclusions, limits, bytes: 0,
                expansions: 0, expanded_bytes: 0, identities: HashMap::new(), authority: Arc::new(()) }),
            sources: Vec::new(), includes: Vec::new(),
        })
    }

    pub fn is_scoped(&self) -> bool { self.scope.is_some() }
    pub fn limits(&self) -> Option<SourceLimits> { self.scope.as_ref().map(|scope| scope.limits) }
    pub fn sources(&self) -> &[SourceFile] { &self.sources }
    pub fn includes(&self) -> &[IncludeEdge] { &self.includes }
    pub fn into_inventory(self) -> (Vec<SourceFile>, Vec<IncludeEdge>) { (self.sources, self.includes) }

    pub fn project_root(&self) -> Option<&Path> {
        self.scope.as_ref()?.roots.iter().find(|root| root.origin == SourceOrigin::Project)
            .map(|root| root.path.as_path())
    }

    pub fn library_root(&self) -> Option<&Path> {
        self.scope.as_ref()?.roots.iter().find(|root| root.origin == SourceOrigin::Library)
            .map(|root| root.path.as_path())
    }

    pub fn probe(&self, path: &Path) -> Result<Option<ApprovedSource>, SourceError> {
        match self.probe_input(path, false)? {
            Some(ApprovedInput::File(file)) => Ok(Some(file)),
            None => Ok(None),
            Some(ApprovedInput::Directory { .. }) => Err(SourceError::new(SourceErrorKind::NotRegular, path)),
        }
    }

    pub(crate) fn probe_input(&self, path: &Path, allow_directory: bool) -> Result<Option<ApprovedInput>, SourceError> {
        let Some(scope) = &self.scope else {
            return Ok(path.canonicalize().ok().map(|path| ApprovedInput::File(ApprovedSource {
                path, origin: SourceOrigin::Unrestricted, file: None, snapshot: None, authority: None,
            })));
        };
        let path = if path.is_absolute() { local_path(path)? } else {
            std::env::current_dir().map_err(|error| SourceError::io(path, error))?.join(path)
        };
        let root = scope.roots.iter().find(|root| path.starts_with(&root.path))
            .ok_or_else(|| SourceError::new(SourceErrorKind::OutsideRoot, &path))?;
        let relative = path.strip_prefix(&root.path).map_err(|_| SourceError::new(SourceErrorKind::OutsideRoot, &path))?;
        let mut directories = vec![root.directory.try_clone().map_err(|error| SourceError::io(&path, error))?];
        let mut selected = root.path.clone();
        let parts: Vec<_> = relative.components().collect();
        if parts.is_empty() && allow_directory {
            for excluded in &scope.excluded {
                if excluded_path(&selected, excluded)? {
                    return Err(SourceError::new(SourceErrorKind::Excluded, &selected));
                }
            }
            return Ok(Some(ApprovedInput::Directory {
                path: selected, directory: directories.remove(0), origin: root.origin,
            }));
        }
        for (index, part) in parts.iter().enumerate() {
            let component = match part {
                Component::CurDir => continue,
                Component::ParentDir if directories.len() > 1 => {
                    directories.pop(); selected.pop(); continue;
                }
                Component::Normal(component) => component,
                _ => return Err(SourceError::new(SourceErrorKind::OutsideRoot, &path)),
            };
            let name = component.to_str().ok_or_else(|| SourceError::new(SourceErrorKind::Encoding, &path))?;
            let reserved_name = name.to_ascii_lowercase();
            selected.push(component);
            if name.chars().any(|ch| ch.is_control() || "<>:\"|?*".contains(ch))
                || name.ends_with(['.', ' ']) || reserved_name == ".git" || reserved_name == ".pax_config"
                || reserved_name == ".env" || reserved_name.starts_with(".env.")
                || reserved_name.starts_with(".xcx-stage-")
                || matches!(reserved_name.as_str(), ".ssh" | ".aws" | ".azure" | ".gnupg")
            {
                return Err(SourceError::new(SourceErrorKind::Excluded, &selected));
            }
            for excluded in &scope.excluded {
                if excluded_path(&selected, excluded)? {
                    return Err(SourceError::new(SourceErrorKind::Excluded, &selected));
                }
            }
            let directory = directories.last().ok_or_else(|| SourceError::new(SourceErrorKind::OutsideRoot, &path))?;
            let metadata = match directory.symlink_metadata(component) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(SourceError::io(&selected, error)),
            };
            if is_link(&metadata) { return Err(SourceError::new(SourceErrorKind::Link, &selected)); }
            if index + 1 < parts.len() {
                if !metadata.is_dir() { return Err(SourceError::new(SourceErrorKind::NotRegular, &selected)); }
                directories.push(directory.open_dir_nofollow(component).map_err(|error| SourceError::io(&selected, error))?);
            } else {
                if metadata.is_dir() && allow_directory {
                    let directory = directory.open_dir_nofollow(component).map_err(|error| SourceError::io(&selected, error))?;
                    return Ok(Some(ApprovedInput::Directory { path: selected, directory, origin: root.origin }));
                }
                if !metadata.is_file() { return Err(SourceError::new(SourceErrorKind::NotRegular, &selected)); }
                let mut options = OpenOptions::new();
                options.read(true).follow(FollowSymlinks::No);
                #[cfg(unix)]
                {
                    use cap_std::fs::OpenOptionsExt;
                    options.custom_flags(libc::O_NONBLOCK);
                }
                let file = directory.open_with(component, &options).map_err(|error| SourceError::io(&selected, error))?.into_std();
                let native = file.metadata().map_err(|error| SourceError::io(&selected, error))?;
                if !native.is_file() { return Err(SourceError::new(SourceErrorKind::NotRegular, &selected)); }
                let modified = native.modified().map_err(|error| SourceError::io(&selected, error))?;
                return Ok(Some(ApprovedInput::File(ApprovedSource { path: selected, origin: root.origin,
                    file: Some(file), snapshot: Some((native.len(), modified)), authority: Some(scope.authority.clone()) })));
            }
        }
        Err(SourceError::new(SourceErrorKind::NotRegular, &path))
    }

    pub fn read_unrestricted(path: &Path) -> io::Result<String> { fs::read_to_string(path) }

    pub(crate) fn open_approved(&self, mut approved: ApprovedSource) -> Result<File, SourceError> {
        let scope = self.scope.as_ref().ok_or_else(|| SourceError::new(SourceErrorKind::OutsideRoot, &approved.path))?;
        if !approved.authority.as_ref().is_some_and(|authority| Arc::ptr_eq(authority, &scope.authority)) {
            return Err(SourceError::new(SourceErrorKind::OutsideRoot, &approved.path));
        }
        let file = approved.file.take().ok_or_else(|| SourceError::new(SourceErrorKind::Changed, &approved.path))?;
        let metadata = file.metadata().map_err(|error| SourceError::io(&approved.path, error))?;
        let modified = metadata.modified().map_err(|error| SourceError::io(&approved.path, error))?;
        if !metadata.is_file() || Some((metadata.len(), modified)) != approved.snapshot {
            return Err(SourceError::new(SourceErrorKind::Changed, &approved.path));
        }
        Ok(file)
    }

    pub fn read_source(&mut self, approved: ApprovedSource) -> Result<SourceFile, SourceError> {
        if self.scope.is_none() {
            let text = fs::read_to_string(&approved.path).map_err(|error| SourceError::io(&approved.path, error))?;
            return Ok(SourceFile {
                id: 0, path: approved.path, origin: approved.origin,
                text: text.into(), identity: None,
            });
        }
        let (identity, mut source) = self.read_approved(approved)?;
        let scope = self.scope.as_mut().ok_or_else(|| SourceError::new(SourceErrorKind::OutsideRoot, &source.path))?;
        if let Some(&id) = scope.identities.get(&identity) {
            if self.sources[id].text != source.text { return Err(SourceError::new(SourceErrorKind::Changed, &source.path)); }
            source.id = id; source.text = self.sources[id].text.clone();
            return Ok(source);
        }
        if self.sources.len() >= scope.limits.files || source.text.len() as u64 > scope.limits.total_bytes.saturating_sub(scope.bytes) {
            return Err(SourceError::new(SourceErrorKind::Limit, &source.path));
        }
        source.id = self.sources.len();
        scope.bytes += source.text.len() as u64;
        scope.identities.insert(identity, source.id);
        self.sources.push(source.clone());
        Ok(source)
    }

    fn read_approved(&self, mut approved: ApprovedSource) -> Result<(Arc<Handle>, SourceFile), SourceError> {
        let scope = self.scope.as_ref().ok_or_else(|| SourceError::new(SourceErrorKind::OutsideRoot, &approved.path))?;
        if !approved.authority.as_ref().is_some_and(|authority| Arc::ptr_eq(authority, &scope.authority)) {
            return Err(SourceError::new(SourceErrorKind::OutsideRoot, &approved.path));
        }
        let file = approved.file.take().ok_or_else(|| SourceError::new(SourceErrorKind::Changed, &approved.path))?;
        let mut identity = Handle::from_file(file).map_err(|error| SourceError::io(&approved.path, error))?;
        let before = identity.as_file().metadata().map_err(|error| SourceError::io(&approved.path, error))?;
        let modified = before.modified().map_err(|error| SourceError::io(&approved.path, error))?;
        if !before.is_file() || Some((before.len(), modified)) != approved.snapshot {
            return Err(SourceError::new(SourceErrorKind::Changed, &approved.path));
        }
        if before.len() > scope.limits.file_bytes { return Err(SourceError::new(SourceErrorKind::Limit, &approved.path)); }
        if !scope.identities.contains_key(&identity)
            && (self.sources.len() >= scope.limits.files
                || before.len() > scope.limits.total_bytes.saturating_sub(scope.bytes))
        {
            return Err(SourceError::new(SourceErrorKind::Limit, &approved.path));
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(before.len() as usize).map_err(|_| SourceError::new(SourceErrorKind::Limit, &approved.path))?;
        identity.as_file_mut().take(scope.limits.file_bytes + 1).read_to_end(&mut bytes).map_err(|error| SourceError::io(&approved.path, error))?;
        let after = identity.as_file().metadata().map_err(|error| SourceError::io(&approved.path, error))?;
        if bytes.len() as u64 > scope.limits.file_bytes { return Err(SourceError::new(SourceErrorKind::Limit, &approved.path)); }
        if after.len() != before.len() || after.modified().map_err(|error| SourceError::io(&approved.path, error))? != modified {
            return Err(SourceError::new(SourceErrorKind::Changed, &approved.path));
        }
        let text = String::from_utf8(bytes).map_err(|_| SourceError::new(SourceErrorKind::Encoding, &approved.path))?;
        let identity = Arc::new(identity);
        Ok((identity.clone(), SourceFile {
            id: 0, path: approved.path, origin: approved.origin,
            text: text.into(), identity: Some(identity),
        }))
    }

    pub fn begin_include(&mut self, depth: usize, path: &Path) -> Result<(), SourceError> {
        if let Some(scope) = &mut self.scope {
            if depth > scope.limits.include_depth || scope.expansions >= scope.limits.include_expansions {
                return Err(SourceError::new(SourceErrorKind::Limit, path));
            }
            scope.expansions += 1;
        }
        Ok(())
    }

    pub fn charge_parse(&mut self, source: &SourceFile) -> Result<(), SourceError> {
        if let Some(scope) = &mut self.scope {
            if source.text.len() as u64 > scope.limits.expanded_bytes.saturating_sub(scope.expanded_bytes) {
                return Err(SourceError::new(SourceErrorKind::Limit, &source.path));
            }
            scope.expanded_bytes += source.text.len() as u64;
        }
        Ok(())
    }

    pub fn record_include(&mut self, edge: IncludeEdge) {
        if self.is_scoped() { self.includes.push(edge); }
    }

    pub fn verify_sources(&self) -> Result<(), SourceError> {
        if self.is_scoped() {
            let mut checked = std::collections::HashSet::new();
            for source in &self.sources {
                self.verify_source(source)?;
                checked.insert(source.path.clone());
            }
            for edge in &self.includes {
                if checked.insert(edge.resolved_path.clone()) {
                    let source = self.sources.get(edge.to)
                        .ok_or_else(|| SourceError::new(SourceErrorKind::Changed, &edge.resolved_path))?;
                    self.verify_source_at(&edge.resolved_path, source)?;
                }
            }
        }
        Ok(())
    }

    pub fn verify_source(&self, source: &SourceFile) -> Result<(), SourceError> {
        self.verify_source_at(&source.path, source)
    }

    fn verify_source_at(&self, path: &Path, source: &SourceFile) -> Result<(), SourceError> {
        let approved = self.probe(path)?
            .ok_or_else(|| SourceError::new(SourceErrorKind::Changed, path))?;
        let (identity, current) = self.read_approved(approved)?;
        if source.identity.as_ref() != Some(&identity) || current.text != source.text {
            return Err(SourceError::new(SourceErrorKind::Changed, path));
        }
        Ok(())
    }
}

impl SourceRoot {
    fn open(path: &Path, origin: SourceOrigin) -> Result<Self, SourceError> {
        let absolute = if path.is_absolute() { local_path(path)? } else {
            let current = std::env::current_dir().map_err(|error| SourceError::io(path, error))?;
            local_path(&current)?.join(path)
        };
        let mut parts = absolute.components().peekable();
        let mut selected = PathBuf::new();
        while parts.peek().is_some_and(|part| matches!(part, Component::Prefix(_) | Component::RootDir)) {
            if let Some(part) = parts.next() { selected.push(part.as_os_str()); }
        }
        if !selected.is_absolute() { return Err(SourceError::new(SourceErrorKind::OutsideRoot, path)); }
        let anchor = Dir::open_ambient_dir(&selected, cap_std::ambient_authority())
            .map_err(|error| SourceError::io(&selected, error))?;
        let mut directories = vec![anchor];
        for part in parts {
            let component = match part {
                Component::CurDir => continue,
                Component::ParentDir if directories.len() > 1 => {
                    directories.pop();
                    selected.pop();
                    continue;
                }
                Component::Normal(component) => component,
                _ => return Err(SourceError::new(SourceErrorKind::OutsideRoot, path)),
            };
            selected.push(component);
            let parent = directories.last().ok_or_else(|| SourceError::new(SourceErrorKind::OutsideRoot, path))?;
            let metadata = parent.symlink_metadata(component).map_err(|error| SourceError::io(&selected, error))?;
            if is_link(&metadata) { return Err(SourceError::new(SourceErrorKind::Link, &selected)); }
            if !metadata.is_dir() { return Err(SourceError::new(SourceErrorKind::NotRegular, &selected)); }
            directories.push(parent.open_dir_nofollow(component).map_err(|error| SourceError::io(&selected, error))?);
        }
        match directories.pop() {
            Some(directory) => Ok(Self { path: selected, directory, origin }),
            None => Err(SourceError::new(SourceErrorKind::OutsideRoot, path)),
        }
    }
}

fn is_link(metadata: &cap_std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        metadata.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    { metadata.is_symlink() }
}

fn local_path(path: &Path) -> Result<PathBuf, SourceError> {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let mut components = path.components();
        if let Some(Component::Prefix(prefix)) = components.next() {
            match prefix.kind() {
                Prefix::VerbatimDisk(drive) => {
                    let mut result = PathBuf::from(format!("{}:\\", char::from(drive)));
                    result.extend(components.filter(|part| !matches!(part, Component::RootDir)));
                    return Ok(result);
                }
                Prefix::Disk(_) => return Ok(path.to_path_buf()),
                _ => return Err(SourceError::new(SourceErrorKind::OutsideRoot, path)),
            }
        }
    }
    Ok(path.to_path_buf())
}

fn excluded_path(path: &Path, excluded: &Path) -> Result<bool, SourceError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
        let mut parts = path.components();
        for expected in excluded.components() {
            let Some(actual) = parts.next() else { return Ok(false); };
            let actual: Vec<u16> = actual.as_os_str().encode_wide().collect();
            let expected: Vec<u16> = expected.as_os_str().encode_wide().collect();
            let actual_len = i32::try_from(actual.len()).map_err(|_| SourceError::new(SourceErrorKind::Limit, path))?;
            let expected_len = i32::try_from(expected.len()).map_err(|_| SourceError::new(SourceErrorKind::Limit, path))?;
            let result = unsafe {
                CompareStringOrdinal(actual.as_ptr(), actual_len, expected.as_ptr(), expected_len, windows_sys::Win32::Foundation::TRUE)
            };
            if result == 0 { return Err(SourceError::io(path, io::Error::last_os_error())); }
            if result != CSTR_EQUAL { return Ok(false); }
        }
        Ok(true)
    }
    #[cfg(not(windows))]
    { Ok(path.starts_with(excluded)) }
}

pub fn find_install_lib() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let mut current = executable.parent();
    while let Some(directory) = current {
        let candidate = directory.join("lib");
        if candidate.is_dir() { return Some(candidate); }
        current = directory.parent();
    }
    None
}
