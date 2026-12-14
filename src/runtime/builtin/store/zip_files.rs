use super::archive_output::ArchiveOutput;
use super::archive_paths::{ArchiveError, ArchiveResult, is_link, open_directory, open_file, split_path};
use crate::vm::core::executor::Executor;
use crate::vm::core::vm::OpResult;
use crate::vm::value::Value;
use cap_std::fs::Dir;
use caseless::Caseless;
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use unicode_normalization::UnicodeNormalization;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn path_string(value: Value) -> ArchiveResult<String> {
    if !value.is_string() {
        return Err(ArchiveError::Unavailable);
    }
    std::str::from_utf8(&value.as_string().data)
        .map(str::to_owned)
        .map_err(|_| ArchiveError::InvalidPath)
}

fn path_key(path: &str) -> String {
    path.chars().nfkd().default_case_fold().nfkd().collect()
}

fn archive_paths(paths: Value, target: &str) -> ArchiveResult<Vec<String>> {
    if !paths.is_array() {
        return Err(ArchiveError::Unavailable);
    }
    let paths = paths.as_array();
    let paths = paths.read();
    if paths.is_empty() {
        return Err(ArchiveError::Unavailable);
    }
    let mut entries = Vec::with_capacity(paths.len());
    let mut keys = HashSet::with_capacity(paths.len());
    let target_key = path_key(target);
    for &value in paths.iter() {
        let path = path_string(value)?;
        split_path(&path)?;
        let key = path_key(&path);
        if key == target_key || !keys.insert(key) {
            return Err(ArchiveError::Unavailable);
        }
        entries.push(path);
    }
    for key in &keys {
        if key.match_indices('/').any(|(index, _)| keys.contains(&key[..index])) {
            return Err(ArchiveError::Unavailable);
        }
    }
    Ok(entries)
}

fn write_archive(paths: Value, target: Value) -> ArchiveResult<()> {
    let target = path_string(target)?;
    let (parent, name) = split_path(&target)?;
    let paths = archive_paths(paths, &target)?;
    let root = Dir::open_ambient_dir(".", cap_std::ambient_authority())?;
    let parent = open_directory(&root, parent)?;
    match parent.symlink_metadata(name) {
        Ok(metadata) if is_link(&metadata) => return Err(ArchiveError::InvalidPath),
        Ok(_) => return Err(ArchiveError::Unavailable),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    let (stage, file) = ArchiveOutput::create(&parent)?;
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o644);
    for path in paths {
        let (mut file, size) = open_file(&root, &path)?;
        writer.start_file(path, options.large_file(size >= u64::from(u32::MAX)))
            .map_err(io::Error::from)?;
        io::copy(&mut file, &mut writer)?;
    }
    let file = writer.finish().map_err(io::Error::from)?;
    file.sync_all()?;
    drop(file);
    stage.publish(&parent, name)?;
    Ok(())
}

pub(crate) fn zip_files_value(paths: Value, target: Value, ip: usize) -> Option<bool> {
    match write_archive(paths, target) {
        Ok(()) => Some(true),
        Err(ArchiveError::Unavailable) => Some(false),
        Err(ArchiveError::InvalidPath) => {
            Executor::raise_runtime_fatal_active("Security violation - invalid path in store.zipFiles".to_owned(), ip);
            None
        }
    }
}

pub(crate) fn execute(dst: u8, paths: u8, target: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let Some(written) = zip_files_value(locals[paths as usize], locals[target as usize], ip) else {
        return OpResult::Halt;
    };
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = Value::from_bool(written);
    OpResult::Continue
}
