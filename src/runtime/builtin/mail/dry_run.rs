use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, DirBuilder, File, OpenOptions};
use rand::TryRngCore;
use std::io::{ErrorKind, Write};
use super::config::MailConfig;
use super::error::{OutputFailure, OutputPhase, PreparationError, PreparationResult};
use super::files::{MailFiles, FileIdentity, close, file_identity, is_link};
use super::message::{MessageFields, PreparedMessage, prepare};
use super::resources::MailResources;

pub struct DryRunReceipt {
    pub accepted: usize,
    pub message_id: String,
    pub dry_run: bool,
}

pub struct StagedOutput {
    directory: Option<Dir>,
    file: Option<File>,
    identity: Option<FileIdentity>,
}

impl StagedOutput {
    pub fn create(outbox: &Dir) -> PreparationResult<Self> {
        Self::create_stage(outbox).map_err(OutputFailure::report)
    }

    fn create_stage(outbox: &Dir) -> Result<Self, OutputFailure> {
        let phase = OutputPhase::CreateStage;
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        {
            use cap_std::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        #[cfg(not(unix))]
        let _ = &mut builder;
        for _ in 0..16 {
            let mut random = [0; 16];
            rand::rngs::OsRng.try_fill_bytes(&mut random).map_err(|_| phase.failure(ErrorKind::Other))?;
            let name = format!(".mail-{:032x}", u128::from_be_bytes(random));
            match outbox.create_dir_with(&name, &builder) {
                Ok(()) => {},
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(phase.failure(error.kind())),
            }
            let directory = phase.io(outbox.open_dir_nofollow(name))?;
            let mut output = Self { directory: Some(directory), file: None, identity: None };
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true).follow(FollowSymlinks::No);
            #[cfg(unix)]
            {
                use cap_std::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            #[cfg(windows)]
            {
                use cap_std::fs::OpenOptionsExt;
                options.share_mode(0);
            }
            let file = phase.io(output.directory.as_ref().unwrap().open_with("message", &options))?;
            output.file = Some(file);
            output.identity = Some(OutputPhase::VerifyOwnership.io(file_identity(output.file.as_ref().unwrap()))?);
            return Ok(output);
        }
        Err(phase.failure(ErrorKind::AlreadyExists))
    }

    pub fn write(&mut self, bytes: &[u8]) -> PreparationResult<()> {
        let phase = OutputPhase::Write;
        let file = self.file.as_mut()
            .ok_or_else(|| phase.failure(ErrorKind::InvalidInput).report())?;
        phase.io(file.write_all(bytes)).map_err(OutputFailure::report)
    }

    pub fn finish(mut self, outbox: &Dir, id: &str) -> PreparationResult<()> {
        if id.is_empty() || id.len() > 128 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
            let _ = self.abort();
            return Err(PreparationError::PathViolation);
        }
        let result = self.publish(outbox, id);
        let cleanup = self.cleanup();
        result.and(cleanup).map_err(OutputFailure::report)
    }

    fn publish(&mut self, outbox: &Dir, id: &str) -> Result<(), OutputFailure> {
        let file = self.file.take().ok_or_else(|| OutputPhase::Sync.failure(ErrorKind::InvalidInput))?;
        let synced = OutputPhase::Sync.io(file.sync_all());
        let closed = OutputPhase::Close.io(close(file));
        synced.and(closed)?;
        self.verify_owned()?;
        let phase = OutputPhase::Publish;
        let directory = self.directory.as_ref().ok_or_else(|| phase.failure(ErrorKind::InvalidInput))?;
        phase.io(directory.hard_link("message", outbox, format!("{id}.eml")))
    }

    pub fn abort(mut self) -> PreparationResult<()> {
        self.cleanup().map_err(OutputFailure::report)
    }

    fn verify_owned(&self) -> Result<(), OutputFailure> {
        let phase = OutputPhase::VerifyOwnership;
        let directory = self.directory.as_ref().ok_or_else(|| phase.failure(ErrorKind::InvalidInput))?;
        let metadata = phase.io(directory.symlink_metadata("message"))?;
        if is_link(&metadata) || !metadata.is_file() {
            return Err(phase.failure(ErrorKind::PermissionDenied));
        }
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        let file = phase.io(directory.open_with("message", &options))?;
        let identity = phase.io(file_identity(&file));
        let closed = OutputPhase::Close.io(close(file));
        let identity = identity?;
        closed?;
        if Some(identity) != self.identity {
            return Err(phase.failure(ErrorKind::PermissionDenied));
        }
        Ok(())
    }

    fn cleanup(&mut self) -> Result<(), OutputFailure> {
        OutputPhase::Close.io(self.file.take().map(close).transpose())?;
        if self.directory.is_none() { return Ok(()); }
        let phase = OutputPhase::Cleanup;
        if self.identity.is_some() {
            self.verify_owned()?;
            phase.io(self.directory.as_ref().unwrap().remove_file("message"))?;
            self.identity = None;
        }
        phase.io(self.directory.take().unwrap().remove_open_dir())
    }
}

impl Drop for StagedOutput {
    fn drop(&mut self) {
        if self.directory.is_some() {
            if let Err(error) = self.cleanup() {
                error.report();
            }
        }
    }
}

pub fn publish(prepared: PreparedMessage, files: &MailFiles) -> PreparationResult<DryRunReceipt> {
    if !prepared.is_dry_run() {
        return Err(crate::mail::contract::MailError::Configuration("dry-run output requires dry_run").into());
    }
    let outbox = files.open_outbox()?;
    let mut output = StagedOutput::create(&outbox)?;
    if let Err(error) = output.write(prepared.bytes()) {
        let _ = output.abort();
        return Err(error);
    }
    output.finish(&outbox, prepared.file_id())?;
    Ok(DryRunReceipt { accepted: 0, message_id: prepared.message_id().to_owned(), dry_run: true })
}

pub fn run(config: &MailConfig, fields: &MessageFields<'_>, files: &MailFiles, resources: &MailResources) -> PreparationResult<DryRunReceipt> {
    publish(prepare(config, fields, files, resources)?, files)
}
