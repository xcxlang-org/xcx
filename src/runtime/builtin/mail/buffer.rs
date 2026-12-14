use crate::mail::contract::MailError;
use super::error::PreparationResult;
use super::resources::Workspace;

pub(super) fn reserve(bytes: &mut Vec<u8>, capacity: usize, workspace: &mut Workspace) -> PreparationResult<()> {
    if capacity > bytes.capacity() {
        workspace.reserve(capacity)?;
        let mut next = Vec::new();
        next.try_reserve_exact(capacity).map_err(|_| MailError::Capacity)?;
        next.extend_from_slice(bytes);
        let previous = std::mem::replace(bytes, next);
        let previous_capacity = previous.capacity();
        drop(previous);
        workspace.release(previous_capacity);
    }
    Ok(())
}

pub(super) fn append(bytes: &mut Vec<u8>, input: &[u8], limit: usize, workspace: &mut Workspace) -> PreparationResult<()> {
    let needed = bytes.len().checked_add(input.len()).filter(|length| *length <= limit).ok_or(MailError::Capacity)?;
    if needed > bytes.capacity() {
        reserve(bytes, needed.max(bytes.capacity().saturating_mul(2)).max(1024).min(limit), workspace)?;
    }
    bytes.extend_from_slice(input);
    Ok(())
}
