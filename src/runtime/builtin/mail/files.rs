use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use super::error::{OutputFailure, OutputPhase, PreparationError, PreparationResult};

pub struct MailFiles {
    root: Dir,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FileIdentity(u64, u64);

pub(super) fn file_identity(file: &File) -> std::io::Result<FileIdentity> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
        let mut information = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), information.as_mut_ptr()) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let information = unsafe { information.assume_init() };
        Ok(FileIdentity(u64::from(information.dwVolumeSerialNumber),
            u64::from(information.nFileIndexHigh) << 32 | u64::from(information.nFileIndexLow)))
    }
    #[cfg(unix)]
    {
        use cap_std::fs::MetadataExt;
        let metadata = file.metadata()?;
        Ok(FileIdentity(metadata.dev(), metadata.ino()))
    }
}

pub(super) fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        metadata.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    { metadata.file_type().is_symlink() }
}

fn relative_path(value: &str) -> PreparationResult<String> {
    if value.is_empty() || value.len() > 8192 || value.starts_with(['/', '\\'])
        || value.bytes().any(|byte| byte == 0 || byte == b':')
    { return Err(PreparationError::PathViolation); }
    let normalized = value.replace('\\', "/");
    for component in normalized.split('/') {
        let base = component.split('.').next().unwrap_or_default();
        let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
            .iter().any(|name| base.eq_ignore_ascii_case(name))
            || (base.len() == 4 && base.as_bytes()[..3].eq_ignore_ascii_case(b"COM")
                && matches!(base.as_bytes()[3], b'1'..=b'9'))
            || (base.len() == 4 && base.as_bytes()[..3].eq_ignore_ascii_case(b"LPT")
                && matches!(base.as_bytes()[3], b'1'..=b'9'));
        if component.is_empty() || component == "." || component == ".."
            || component.ends_with(['.', ' ']) || reserved
        { return Err(PreparationError::PathViolation); }
    }
    Ok(normalized)
}

fn open_failure(directory: &Dir, name: &str, failure: PreparationError) -> PreparationError {
    match directory.symlink_metadata(name) {
        Ok(metadata) if is_link(&metadata) => PreparationError::PathViolation,
        _ => failure,
    }
}

impl MailFiles {
    pub fn new(root: Dir) -> Self { Self { root } }

    pub fn open_attachment(&self, path: &str) -> PreparationResult<File> {
        let path = relative_path(path)?;
        let mut components = path.split('/').peekable();
        let mut directory = self.root.try_clone().map_err(|_| PreparationError::AttachmentIo)?;
        while let Some(component) = components.next() {
            let metadata = directory.symlink_metadata(component).map_err(|_| PreparationError::AttachmentIo)?;
            if is_link(&metadata) { return Err(PreparationError::PathViolation); }
            if components.peek().is_some() {
                if !metadata.is_dir() { return Err(PreparationError::AttachmentIo); }
                directory = directory.open_dir_nofollow(component)
                    .map_err(|_| open_failure(&directory, component, PreparationError::AttachmentIo))?;
            } else {
                if !metadata.is_file() { return Err(PreparationError::AttachmentIo); }
                let mut options = OpenOptions::new();
                options.read(true).follow(FollowSymlinks::No);
                #[cfg(unix)]
                {
                    use cap_std::fs::OpenOptionsExt;
                    options.custom_flags(libc::O_NONBLOCK);
                }
                let file = directory.open_with(component, &options)
                    .map_err(|_| open_failure(&directory, component, PreparationError::AttachmentIo))?;
                let opened = file.metadata().map_err(|_| PreparationError::AttachmentIo)?;
                if is_link(&opened) { return Err(PreparationError::PathViolation); }
                if !opened.is_file() { return Err(PreparationError::AttachmentIo); }
                return Ok(file);
            }
        }
        Err(PreparationError::PathViolation)
    }

    pub fn open_outbox(&self) -> PreparationResult<Dir> {
        let phase = OutputPhase::OpenOutbox;
        match self.root.create_dir("mail_outbox") {
            Ok(()) => {},
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
            Err(error) => return Err(phase.failure(error.kind()).report()),
        }
        let metadata = phase.io(self.root.symlink_metadata("mail_outbox")).map_err(OutputFailure::report)?;
        if is_link(&metadata) { return Err(PreparationError::PathViolation); }
        if !metadata.is_dir() {
            return Err(phase.failure(std::io::ErrorKind::NotADirectory).report());
        }
        self.root.open_dir_nofollow("mail_outbox")
            .map_err(|error| {
                let kind = open_failure(&self.root, "mail_outbox", PreparationError::Output);
                if kind.is_fatal() { kind } else { phase.failure(error.kind()).report() }
            })
    }
}

pub(super) fn close(file: File) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        let handle = file.into_std().into_raw_handle();
        if unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    #[cfg(unix)]
    {
        use std::os::fd::IntoRawFd;
        if unsafe { libc::close(file.into_std().into_raw_fd()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}
