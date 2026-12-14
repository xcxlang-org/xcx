#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

use xcx::runtime::memory::{MemoryMetric, sample_process_memory};

#[test]
fn samples_native_process_memory() {
    let sample = sample_process_memory().expect("Native memory sampling failed");
    assert!(sample.bytes > 0);

    #[cfg(windows)]
    assert_eq!(sample.metric, MemoryMetric::PrivateCommittedBytes);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    assert_eq!(sample.metric, MemoryMetric::PeakResidentSetBytes);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn resident_peak_remains_after_touched_allocation_is_released() {
    let before = sample_process_memory().expect("Initial memory sampling failed");
    let allocation = vec![0x5au8; 16 * 1024 * 1024];
    std::hint::black_box(allocation.as_slice());
    let allocated = sample_process_memory().expect("Allocated memory sampling failed");
    assert!(allocated.bytes >= allocation.len() as u64);
    assert!(allocated.bytes >= before.bytes);
    drop(allocation);

    let released = sample_process_memory().expect("Released memory sampling failed");
    assert!(released.bytes >= allocated.bytes);
}
