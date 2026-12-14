use std::mem::size_of;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::transport::HttpFailure;

const REQUEST_LIMIT: usize = 128 * 1024 * 1024;
const SHARED_LIMIT: usize = 256 * 1024 * 1024;

#[derive(Default)]
pub(super) struct HttpBudget(Arc<AtomicUsize>);

#[derive(Clone)]
pub(super) struct Workspace {
    shared: Arc<AtomicUsize>,
    operation: Arc<AtomicUsize>,
}

pub(super) struct Lease {
    workspace: Workspace,
    bytes: usize,
}

impl HttpBudget {
    pub(super) fn workspace(&self) -> Workspace {
        Workspace { shared: Arc::clone(&self.0), operation: Arc::new(AtomicUsize::new(0)) }
    }
}

impl Workspace {
    pub(super) fn lease(&self) -> Lease {
        Lease { workspace: self.clone(), bytes: 0 }
    }
}

impl Lease {
    pub(super) fn sibling(&self) -> Self {
        self.workspace.lease()
    }

    pub(super) fn reserve(&mut self, bytes: usize) -> Result<(), HttpFailure> {
        charge(&self.workspace.operation, bytes, REQUEST_LIMIT)?;
        if let Err(error) = charge(&self.workspace.shared, bytes, SHARED_LIMIT) {
            self.workspace.operation.fetch_sub(bytes, Ordering::Relaxed);
            return Err(error);
        }
        self.bytes += bytes;
        Ok(())
    }

    pub(super) fn release(&mut self, bytes: usize) {
        self.bytes -= bytes;
        self.workspace.shared.fetch_sub(bytes, Ordering::Relaxed);
        self.workspace.operation.fetch_sub(bytes, Ordering::Relaxed);
    }

    pub(super) fn grow<T>(&mut self, buffer: &mut Vec<T>, required: usize, limit: usize) -> Result<(), HttpFailure> {
        if required > limit {
            return Err(HttpFailure::Capacity);
        }
        if required <= buffer.capacity() {
            return Ok(());
        }
        let capacity = required.checked_next_power_of_two().unwrap_or(limit).min(limit);
        self.grow_to(buffer, capacity)
    }

    pub(super) fn grow_compact<T>(&mut self, buffer: &mut Vec<T>, required: usize) -> Result<(), HttpFailure> {
        let current = buffer.capacity();
        if required <= current {
            return Ok(());
        }
        let capacity = current.saturating_add(current.div_ceil(4)).max(required);
        self.grow_to(buffer, capacity)
    }

    fn grow_to<T>(&mut self, buffer: &mut Vec<T>, capacity: usize) -> Result<(), HttpFailure> {
        let previous = bytes_for::<T>(buffer.capacity())?;
        let mut next = self.allocate::<T>(capacity)?;
        next.append(buffer);
        let old = std::mem::replace(buffer, next);
        drop(old);
        self.release(previous);
        Ok(())
    }

    pub(super) fn allocate<T>(&mut self, capacity: usize) -> Result<Vec<T>, HttpFailure> {
        let bytes = bytes_for::<T>(capacity)?;
        self.reserve(bytes)?;
        let mut buffer = Vec::new();
        if buffer.try_reserve_exact(capacity).is_err() {
            self.release(bytes);
            return Err(HttpFailure::Capacity);
        }
        Ok(buffer)
    }

    pub(super) fn reserve_arc<T>(&mut self) -> Result<(), HttpFailure> {
        self.reserve(size_of::<T>() + 2 * size_of::<usize>())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.release(self.bytes);
    }
}

pub(super) fn bytes_for<T>(capacity: usize) -> Result<usize, HttpFailure> {
    capacity.checked_mul(size_of::<T>()).ok_or(HttpFailure::Capacity)
}

fn charge(counter: &AtomicUsize, bytes: usize, limit: usize) -> Result<(), HttpFailure> {
    counter.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
        used.checked_add(bytes).filter(|total| *total <= limit)
    }).map(|_| ()).map_err(|_| HttpFailure::Capacity)
}

#[cfg(test)]
#[path = "../../../../tests/network_qualification/http_workspace_accounting.rs"]
mod accounting_tests;
