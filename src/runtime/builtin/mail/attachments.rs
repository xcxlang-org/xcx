use std::io::Read;
use crate::mail::contract::{MailError, MESSAGE_SIZE_LIMIT};
use super::buffer;
use super::error::{PreparationError, PreparationResult};
use super::files::{MailFiles, close};
use super::resources::Workspace;

pub(super) struct Attachment {
    pub filename: String,
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
}

pub fn read_bounded(mut input: impl Read, limit: usize, workspace: &mut Workspace) -> PreparationResult<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let read_limit = chunk.len().min(limit.saturating_sub(bytes.len()).saturating_add(1));
        let count = input.read(&mut chunk[..read_limit]).map_err(|_| PreparationError::AttachmentIo)?;
        if count == 0 { return Ok(bytes); }
        buffer::append(&mut bytes, &chunk[..count], limit, workspace)?;
    }
}

pub(super) fn load(files: &MailFiles, path: &str, minimum_mime: &mut usize, workspace: &mut Workspace) -> PreparationResult<Attachment> {
    let limit = MESSAGE_SIZE_LIMIT.checked_sub(*minimum_mime).ok_or(MailError::Capacity)?;
    let file = files.open_attachment(path)?;
    let read = read_bounded(&file, limit, workspace);
    let closed = close(file).map_err(|_| PreparationError::AttachmentIo);
    let bytes = match (read, closed) {
        (Ok(bytes), Ok(())) => bytes,
        (Err(error), _) | (_, Err(error)) => return Err(error),
    };
    *minimum_mime = minimum_mime.checked_add(bytes.len()).filter(|size| *size <= MESSAGE_SIZE_LIMIT).ok_or(MailError::Capacity)?;
    let filename = path.rsplit(['/', '\\']).next().ok_or(PreparationError::PathViolation)?.to_owned();
    let extension = filename.rsplit_once('.').map(|(_, extension)| extension);
    let content_type = match extension {
        Some(value) if value.eq_ignore_ascii_case("png") => "image/png",
        Some(value) if value.eq_ignore_ascii_case("jpg") || value.eq_ignore_ascii_case("jpeg") => "image/jpeg",
        Some(value) if value.eq_ignore_ascii_case("gif") => "image/gif",
        Some(value) if value.eq_ignore_ascii_case("webp") => "image/webp",
        Some(value) if value.eq_ignore_ascii_case("pdf") => "application/pdf",
        Some(value) if value.eq_ignore_ascii_case("txt") => "text/plain",
        Some(value) if value.eq_ignore_ascii_case("html") || value.eq_ignore_ascii_case("htm") => "text/html",
        Some(value) if value.eq_ignore_ascii_case("csv") => "text/csv",
        Some(value) if value.eq_ignore_ascii_case("json") => "application/json",
        Some(value) if value.eq_ignore_ascii_case("xml") => "application/xml",
        _ => "application/octet-stream",
    };
    Ok(Attachment { filename, content_type, bytes })
}
