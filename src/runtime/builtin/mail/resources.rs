use parking_lot::Mutex;
use std::sync::Arc;
use crate::mail::contract::{MailError, CONCURRENT_SEND_LIMIT, SEND_WORKSPACE_LIMIT, WORKSPACE_LIMIT};

#[derive(Default)]
pub struct MailResources {
    usage: Arc<Mutex<Usage>>,
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Usage {
    pub workspace_bytes: usize,
    pub active_sends: usize,
}

impl MailResources {
    pub fn workspace(&self) -> Workspace {
        Workspace { usage: Arc::clone(&self.usage), bytes: 0, send: false }
    }

    pub fn admit_send(&self) -> Result<Workspace, MailError> {
        let mut usage = self.usage.lock();
        if usage.active_sends >= CONCURRENT_SEND_LIMIT {
            return Err(MailError::Capacity);
        }
        usage.active_sends += 1;
        Ok(Workspace { usage: Arc::clone(&self.usage), bytes: 0, send: true })
    }

    pub fn usage(&self) -> Usage {
        *self.usage.lock()
    }
}

pub struct Workspace {
    usage: Arc<Mutex<Usage>>,
    bytes: usize,
    send: bool,
}

impl Workspace {
    pub fn reserve(&mut self, bytes: usize) -> Result<(), MailError> {
        let next = self.bytes.checked_add(bytes).ok_or(MailError::Capacity)?;
        if self.send && next > SEND_WORKSPACE_LIMIT {
            return Err(MailError::Capacity);
        }
        let mut usage = self.usage.lock();
        let total = usage.workspace_bytes.checked_add(bytes).ok_or(MailError::Capacity)?;
        if total > WORKSPACE_LIMIT {
            return Err(MailError::Capacity);
        }
        usage.workspace_bytes = total;
        self.bytes = next;
        Ok(())
    }

    pub fn release(&mut self, bytes: usize) {
        assert!(bytes <= self.bytes);
        let mut usage = self.usage.lock();
        usage.workspace_bytes -= bytes;
        self.bytes -= bytes;
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn reservation(&mut self, bytes: usize) -> Result<Reservation<'_>, MailError> {
        self.reserve(bytes)?;
        Ok(Reservation { workspace: self, bytes })
    }
}

pub struct Reservation<'a> {
    workspace: &'a mut Workspace,
    bytes: usize,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) { self.workspace.release(self.bytes); }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let mut usage = self.usage.lock();
        usage.workspace_bytes -= self.bytes;
        if self.send {
            usage.active_sends -= 1;
        }
    }
}
