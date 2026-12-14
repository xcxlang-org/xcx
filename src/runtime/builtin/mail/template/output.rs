use crate::mail::contract::{MailError, TEMPLATE_OUTPUT_LIMIT};
use super::super::resources::{MailResources, Workspace};

pub(super) struct Output {
    bytes: Vec<u8>,
    workspace: Workspace,
}

impl Output {
    pub fn new(resources: &MailResources) -> Self {
        Self { bytes: Vec::new(), workspace: resources.workspace() }
    }

    pub fn append(&mut self, value: &str) -> Result<(), MailError> {
        let needed = self.bytes.len().checked_add(value.len())
            .filter(|size| *size <= TEMPLATE_OUTPUT_LIMIT)
            .ok_or(MailError::Template("exceeds the output limit"))?;
        if needed > self.bytes.capacity() {
            let capacity = needed.max(self.bytes.capacity().saturating_mul(2)).max(256)
                .min(TEMPLATE_OUTPUT_LIMIT);
            self.workspace.reserve(capacity)?;
            let mut next = Vec::new();
            next.try_reserve_exact(capacity).map_err(|_| MailError::Capacity)?;
            next.extend_from_slice(&self.bytes);
            let old = std::mem::replace(&mut self.bytes, next);
            let old_capacity = old.capacity();
            drop(old);
            self.workspace.release(old_capacity);
        }
        self.bytes.extend_from_slice(value.as_bytes());
        Ok(())
    }

    pub fn escaped(&mut self, value: &str) -> Result<(), MailError> {
        let mut offset = 0;
        for (index, byte) in value.bytes().enumerate() {
            let entity = match byte {
                b'&' => "&amp;",
                b'<' => "&lt;",
                b'>' => "&gt;",
                b'"' => "&quot;",
                b'\'' => "&#39;",
                _ => continue,
            };
            self.append(&value[offset..index])?;
            self.append(entity)?;
            offset = index + 1;
        }
        self.append(&value[offset..])
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}
