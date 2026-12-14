use std::cell::Cell;
use std::ops::Deref;
use std::path::{Path, PathBuf};

pub struct ArtifactDirectory {
    path: PathBuf,
    complete: Cell<bool>,
}

impl ArtifactDirectory {
    pub fn new(suite: &str) -> Self {
        assert!(!suite.is_empty() && suite.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'));
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-artifacts").join(suite);
        std::fs::create_dir_all(&root).expect("create test artifact root");
        loop {
            let path = root.join(format!("{}-{:032x}", std::process::id(), rand::random::<u128>()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self { path, complete: Cell::new(false) },
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create test artifact directory {}: {error}", path.display()),
            }
        }
    }

    pub fn complete(&self) {
        self.complete.set(true);
    }
}

impl Deref for ArtifactDirectory {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for ArtifactDirectory {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for ArtifactDirectory {
    fn drop(&mut self) {
        if self.complete.get() && !std::thread::panicking() {
            std::fs::remove_dir_all(&self.path)
                .unwrap_or_else(|error| panic!("remove completed test artifacts {}: {error}", self.path.display()));
        }
    }
}
