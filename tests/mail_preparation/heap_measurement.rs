use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicUsize, Ordering};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

pub struct MeasuringAllocator;

fn allocated(bytes: usize) {
    let live = LIVE.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK.fetch_max(live, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for MeasuringAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { mimalloc::MiMalloc.alloc(layout) };
        if !pointer.is_null() { allocated(layout.size()); }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { mimalloc::MiMalloc.alloc_zeroed(layout) };
        if !pointer.is_null() { allocated(layout.size()); }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { mimalloc::MiMalloc.dealloc(pointer, layout); }
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        allocated(bytes);
        let replacement = unsafe { mimalloc::MiMalloc.realloc(pointer, layout, bytes) };
        let released = if replacement.is_null() { bytes } else { layout.size() };
        LIVE.fetch_sub(released, Ordering::Relaxed);
        replacement
    }
}

#[derive(Debug)]
pub struct HeapUsage {
    pub peak_bytes: usize,
    pub retained_bytes: usize,
}

pub fn measure(operation: impl FnOnce()) -> HeapUsage {
    let baseline = LIVE.load(Ordering::Relaxed);
    PEAK.store(baseline, Ordering::Relaxed);
    operation();
    HeapUsage {
        peak_bytes: PEAK.load(Ordering::Relaxed).saturating_sub(baseline),
        retained_bytes: LIVE.load(Ordering::Relaxed).saturating_sub(baseline),
    }
}
