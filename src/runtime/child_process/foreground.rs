use parking_lot::{Mutex, MutexGuard};
use std::io::{self, IsTerminal};

static TERMINAL: Mutex<()> = Mutex::new(());

pub(super) struct BackgroundOutput(libc::sigset_t);

impl BackgroundOutput {
    pub(super) fn block() -> io::Result<Self> {
        let mut mask = unsafe { std::mem::zeroed() };
        let mut previous = unsafe { std::mem::zeroed() };
        unsafe {
            libc::sigemptyset(&mut mask);
            libc::sigaddset(&mut mask, libc::SIGTTOU);
        }
        let result = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &mask, &mut previous) };
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
        Ok(Self(previous))
    }
}

impl Drop for BackgroundOutput {
    fn drop(&mut self) {
        let result = unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &self.0, std::ptr::null_mut()) };
        if result != 0 {
            eprintln!("[XCX] Failed to restore child output signal mask: {}", io::Error::from_raw_os_error(result));
        }
    }
}

pub(super) struct Foreground {
    original: Option<libc::pid_t>,
    _lease: MutexGuard<'static, ()>,
}

impl Foreground {
    pub(super) fn claim(child: u32) -> io::Result<Option<Self>> {
        if !io::stdin().is_terminal() {
            return Ok(None);
        }
        let lease = TERMINAL.lock();
        let original = unsafe { libc::tcgetpgrp(libc::STDIN_FILENO) };
        if original == -1 {
            return Err(io::Error::last_os_error());
        }
        if original != unsafe { libc::getpgrp() } {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "terminal is controlled by another process group"));
        }
        let terminal = Self { original: Some(original), _lease: lease };
        set_foreground(child as libc::pid_t)?;
        if unsafe { libc::kill(-(child as libc::pid_t), libc::SIGCONT) } != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(error);
            }
        }
        Ok(Some(terminal))
    }

    pub(super) fn restore(&mut self) -> io::Result<()> {
        if let Some(original) = self.original {
            set_foreground(original)?;
            self.original = None;
        }
        Ok(())
    }
}

impl Drop for Foreground {
    fn drop(&mut self) {
        if let Err(error) = self.restore() {
            eprintln!("[XCX] Failed to restore terminal foreground process group: {error}");
        }
    }
}

fn set_foreground(group: libc::pid_t) -> io::Result<()> {
    let _signals = BackgroundOutput::block()?;
    loop {
        if unsafe { libc::tcsetpgrp(libc::STDIN_FILENO, group) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
