use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, DirBuilder, File, OpenOptions};
use rand::TryRngCore;
use std::io::{self, ErrorKind};

const STAGED_FILE: &str = "archive";

pub(super) struct ArchiveOutput {
    directory: Option<Dir>,
    owns_file: bool,
}

impl ArchiveOutput {
    pub(super) fn create(parent: &Dir) -> io::Result<(Self, File)> {
        let builder = DirBuilder::new();
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        let builder = {
            use cap_std::fs::{DirBuilderExt, OpenOptionsExt};
            let mut builder = builder;
            builder.mode(0o700);
            options.mode(0o600);
            builder
        };
        for _ in 0..16 {
            let mut random = [0; 16];
            rand::rngs::OsRng.try_fill_bytes(&mut random).map_err(io::Error::other)?;
            let name = format!(".xcx-zip-{:032x}", u128::from_be_bytes(random));
            match parent.create_dir_with(&name, &builder) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
            let directory = parent.open_dir_nofollow(&name)?;
            let mut stage = Self { directory: Some(directory), owns_file: false };
            let file = stage.directory.as_ref().unwrap().open_with(STAGED_FILE, &options)?;
            stage.owns_file = true;
            return Ok((stage, file));
        }
        Err(io::Error::new(ErrorKind::AlreadyExists, "could not allocate ZIP staging directory"))
    }

    pub(super) fn publish(&self, parent: &Dir, target: &str) -> io::Result<()> {
        self.directory.as_ref().unwrap().hard_link(STAGED_FILE, parent, target)
    }
}

impl Drop for ArchiveOutput {
    fn drop(&mut self) {
        if let Some(directory) = self.directory.take() {
            if self.owns_file {
                let _ = directory.remove_file(STAGED_FILE);
            }
            let _ = directory.remove_open_dir();
        }
    }
}
