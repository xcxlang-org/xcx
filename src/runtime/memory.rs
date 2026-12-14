use std::io;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryMetric {
    PrivateCommittedBytes,
    PeakResidentSetBytes,
}

impl MemoryMetric {
    pub fn label(self) -> &'static str {
        match self {
            Self::PrivateCommittedBytes => "private committed memory",
            Self::PeakResidentSetBytes => "peak resident set",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemorySample {
    pub bytes: u64,
    pub metric: MemoryMetric,
}

impl MemorySample {
    pub fn mebibytes(self) -> u64 {
        self.bytes / (1024 * 1024)
    }
}

#[cfg(windows)]
pub fn sample_process_memory() -> io::Result<MemorySample> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size,
        ..Default::default()
    };
    let result = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            std::ptr::from_mut(&mut counters).cast(),
            size,
        )
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(MemorySample {
        bytes: counters.PrivateUsage as u64,
        metric: MemoryMetric::PrivateCommittedBytes,
    })
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
pub fn sample_process_memory() -> io::Result<MemorySample> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    let result = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    let usage = unsafe { usage.assume_init() };

    Ok(MemorySample {
        bytes: peak_resident_bytes(usage.ru_maxrss as i64)?,
        metric: MemoryMetric::PeakResidentSetBytes,
    })
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
fn peak_resident_bytes(raw: i64) -> io::Result<u64> {
    let raw = u64::try_from(raw).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, "Negative peak resident set size")
    })?;

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let bytes_per_unit = 1024;
    #[cfg(target_os = "macos")]
    let bytes_per_unit = 1;

    raw.checked_mul(bytes_per_unit).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "Peak resident set size overflow")
    })
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "freebsd")))]
pub fn sample_process_memory() -> io::Result<MemorySample> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Process memory sampling is unsupported on this platform",
    ))
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::sample_process_memory;
    use std::io;
    use std::process::Command;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    };

    const HELPER: &str = "runtime::memory::windows_tests::private_commit_subprocess_helper";

    #[test]
    fn private_commit_falls_after_native_allocation_is_released() -> io::Result<()> {
        let output = Command::new(std::env::current_exe()?)
            .args(["--ignored", "--exact", HELPER, "--nocapture"])
            .output()?;
        assert!(
            output.status.success(),
            "native memory regression failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }

    #[test]
    #[ignore = "subprocess fixture"]
    fn private_commit_subprocess_helper() -> io::Result<()> {
        const ALLOCATION_BYTES: usize = 32 * 1024 * 1024;
        const MINIMUM_CHANGE: u64 = 24 * 1024 * 1024;

        let before = sample_process_memory()?;
        let allocation = unsafe {
            VirtualAlloc(
                std::ptr::null(),
                ALLOCATION_BYTES,
                MEM_RESERVE | MEM_COMMIT,
                PAGE_READWRITE,
            )
        };
        if allocation.is_null() {
            return Err(io::Error::last_os_error());
        }
        let allocated = sample_process_memory();
        if unsafe { VirtualFree(allocation, 0, MEM_RELEASE) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let allocated = allocated?;
        let released = sample_process_memory()?;

        assert!(
            allocated.bytes >= before.bytes.saturating_add(MINIMUM_CHANGE),
            "private commit did not rise: before={}, allocated={}",
            before.bytes, allocated.bytes
        );
        assert!(
            released.bytes.saturating_add(MINIMUM_CHANGE) <= allocated.bytes,
            "private commit did not fall: allocated={}, released={}",
            allocated.bytes, released.bytes
        );
        Ok(())
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", target_os = "freebsd")))]
mod tests {
    use super::peak_resident_bytes;
    use std::io::ErrorKind;

    #[test]
    fn rejects_negative_peak_resident_size() {
        assert_eq!(
            peak_resident_bytes(-1).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    #[test]
    fn normalizes_kibibytes_and_rejects_overflow() {
        assert_eq!(peak_resident_bytes(1025).unwrap(), 1_049_600);
        assert_eq!(
            peak_resident_bytes(i64::MAX).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }

    #[cfg(target_os = "freebsd")]
    #[test]
    fn samples_freebsd_peak_resident_set() {
        let sample = super::sample_process_memory().expect("FreeBSD memory sampling failed");
        assert!(sample.bytes > 0);
        assert_eq!(sample.metric, super::MemoryMetric::PeakResidentSetBytes);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn retains_macos_bytes_without_scaling() {
        assert_eq!(peak_resident_bytes(1_048_577).unwrap(), 1_048_577);
    }
}
