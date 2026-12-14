use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use std::io;

pub(super) enum ArchiveError {
    InvalidPath,
    Unavailable,
}

impl From<io::Error> for ArchiveError {
    fn from(_: io::Error) -> Self {
        Self::Unavailable
    }
}

pub(super) type ArchiveResult<T> = Result<T, ArchiveError>;

pub(super) fn split_path(path: &str) -> ArchiveResult<(&str, &str)> {
    if path.len() > 4096 || path.split('/').any(|part| !valid_component(part)) {
        return Err(ArchiveError::InvalidPath);
    }
    Ok(path.rsplit_once('/').unwrap_or(("", path)))
}

fn valid_component(part: &str) -> bool {
    if part.is_empty() || part.ends_with(['.', ' '])
        || part.chars().any(|ch| ch.is_control() || "<>:\"\\|?*".contains(ch))
    {
        return false;
    }
    let stem = part.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"].into_iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
            })
        })
}

pub(super) fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn check_link(directory: &Dir, name: &str) -> ArchiveResult<Metadata> {
    let metadata = directory.symlink_metadata(name)?;
    if is_link(&metadata) {
        return Err(ArchiveError::InvalidPath);
    }
    Ok(metadata)
}

fn open_failure(directory: &Dir, name: &str, error: io::Error) -> ArchiveError {
    match directory.symlink_metadata(name) {
        Ok(metadata) if is_link(&metadata) => ArchiveError::InvalidPath,
        _ => error.into(),
    }
}

pub(super) fn open_directory(root: &Dir, path: &str) -> ArchiveResult<Dir> {
    let mut directory = root.try_clone()?;
    for part in path.split_terminator('/') {
        if !check_link(&directory, part)?.is_dir() {
            return Err(ArchiveError::Unavailable);
        }
        directory = directory.open_dir_nofollow(part)
            .map_err(|error| open_failure(&directory, part, error))?;
    }
    Ok(directory)
}

pub(super) fn open_file(root: &Dir, path: &str) -> ArchiveResult<(File, u64)> {
    let (parent, name) = split_path(path)?;
    let directory = open_directory(root, parent)?;
    if !check_link(&directory, name)?.is_file() {
        return Err(ArchiveError::Unavailable);
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = directory.open_with(name, &options)
        .map_err(|error| open_failure(&directory, name, error))?;
    let metadata = file.metadata()?;
    if is_link(&metadata) {
        return Err(ArchiveError::InvalidPath);
    }
    if !metadata.is_file() {
        return Err(ArchiveError::Unavailable);
    }
    Ok((file, metadata.len()))
}
