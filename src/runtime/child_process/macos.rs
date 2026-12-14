use std::io;
use std::mem::{MaybeUninit, size_of};
use std::ptr;

pub(super) fn group_is_exited(group: libc::pid_t) -> io::Result<bool> {
    let pids = group_members(group)?;
    for &pid in &pids {
        if is_live_member(pid, group)? {
            return Ok(false);
        }
    }
    Ok(pids.is_empty() || group_members(group)? == pids)
}

fn group_members(group: libc::pid_t) -> io::Result<Vec<libc::pid_t>> {
    let estimate = group_pids(group, &mut [])?;
    let mut pids = Vec::new();
    pids.try_reserve_exact(estimate.max(1))?;
    pids.resize(estimate.max(1), 0);
    loop {
        let count = group_pids(group, &mut pids)?;
        if count < pids.len() {
            pids.truncate(count);
            pids.sort_unstable();
            return Ok(pids);
        }
        let capacity = pids.len().checked_mul(2).ok_or_else(|| {
            io::Error::other("child process group list is too large")
        })?;
        pids.try_reserve_exact(capacity - pids.len())?;
        pids.resize(capacity, 0);
    }
}

fn group_pids(group: libc::pid_t, pids: &mut [libc::pid_t]) -> io::Result<usize> {
    let bytes = libc::c_int::try_from(std::mem::size_of_val(pids))
        .map_err(|_| io::Error::other("child process group list is too large"))?;
    let buffer = if pids.is_empty() { ptr::null_mut() } else { pids.as_mut_ptr().cast() };
    let count = unsafe {
        *libc::__error() = 0;
        libc::proc_listpgrppids(group, buffer, bytes)
    };
    if count > 0 {
        return Ok(count as usize);
    }

    let error = io::Error::last_os_error();
    if count == 0 && error.raw_os_error() == Some(0) {
        Ok(0)
    } else {
        Err(error)
    }
}

fn is_live_member(pid: libc::pid_t, group: libc::pid_t) -> io::Result<bool> {
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let count = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    if count == size {
        let info = unsafe { info.assume_init() };
        return Ok(info.pbi_pgid == group as u32 && info.pbi_status != libc::SZOMB);
    }
    if count == 0 {
        let error = io::Error::last_os_error();
        return match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(false),
            _ => Err(error),
        };
    }
    Err(io::Error::other("incomplete child process information"))
}
