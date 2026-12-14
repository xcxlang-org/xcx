use parking_lot::{Condvar, Mutex};
use std::io;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const DEFAULT_GRACE: Duration = Duration::from_secs(20);
const CANCELLATION_TIMEOUT: Duration = Duration::from_secs(5);

static GRACE: OnceLock<Duration> = OnceLock::new();
static REQUESTED: AtomicBool = AtomicBool::new(false);
static SERVERS: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<State> = Mutex::new(State { complete: false, forced: false, pending: None });
static CHANGED: Condvar = Condvar::new();

struct State {
    complete: bool,
    forced: bool,
    pending: Option<(Instant, Duration)>,
}

pub struct SignalGuard(());

impl Drop for SignalGuard {
    fn drop(&mut self) {
        STATE.lock().complete = true;
        CHANGED.notify_all();
    }
}

pub struct ServerGuard(());

impl Drop for ServerGuard {
    fn drop(&mut self) {
        SERVERS.fetch_sub(1, Ordering::AcqRel);
    }
}

pub fn install() -> io::Result<SignalGuard> {
    let grace = match std::env::var("XCX_SHUTDOWN_GRACE_MS") {
        Ok(value) => Duration::from_millis(value.parse::<u64>().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "XCX_SHUTDOWN_GRACE_MS must be an unsigned integer")
        })?),
        Err(std::env::VarError::NotPresent) => DEFAULT_GRACE,
        Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidInput, error)),
    };
    let total = grace.checked_add(CANCELLATION_TIMEOUT).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "shutdown duration is too large")
    })?;
    if Instant::now().checked_add(total).is_none() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "shutdown duration is too large"));
    }
    GRACE.set(grace).map_err(|_| {
        io::Error::new(io::ErrorKind::AlreadyExists, "shutdown handler is already installed")
    })?;
    std::thread::Builder::new()
        .name("xcx-shutdown".to_string())
        .spawn(coordinate)?;
    if let Err(error) = ctrlc::set_handler(request) {
        STATE.lock().complete = true;
        CHANGED.notify_all();
        return Err(io::Error::other(error));
    }
    Ok(SignalGuard(()))
}

pub fn server_scope() -> ServerGuard {
    SERVERS.fetch_add(1, Ordering::AcqRel);
    ServerGuard(())
}

pub fn is_requested() -> bool {
    REQUESTED.load(Ordering::Acquire)
        || crate::vm::SHUTDOWN.load(Ordering::Acquire)
}

pub fn request() {
    let mut state = STATE.lock();
    if state.complete {
        return;
    }
    if REQUESTED.swap(true, Ordering::AcqRel) {
        state.forced = true;
        CHANGED.notify_all();
        return;
    }
    let grace = if SERVERS.load(Ordering::Acquire) == 0 {
        Duration::ZERO
    } else {
        GRACE.get().copied().unwrap_or(DEFAULT_GRACE)
    };
    state.pending = Some((Instant::now(), grace));
    CHANGED.notify_all();
    drop(state);
    eprintln!("[XCX] Shutdown requested; drain deadline {} ms, cancellation deadline {} ms.",
        grace.as_millis(), CANCELLATION_TIMEOUT.as_millis());
}

fn coordinate() {
    let mut state = STATE.lock();
    let (started, grace) = loop {
        if state.complete {
            return;
        }
        if let Some(pending) = state.pending.take() {
            break pending;
        }
        CHANGED.wait(&mut state);
    };
    let drain_deadline = started + grace;
    while !state.complete && !state.forced {
        let remaining = drain_deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        CHANGED.wait_for(&mut state, remaining);
    }
    if state.complete {
        return;
    }
    if state.forced {
        drop(state);
        super::child_process::force_exit(1);
    }
    crate::vm::SHUTDOWN.store(true, Ordering::Release);
    let deadline = drain_deadline + CANCELLATION_TIMEOUT;
    while !state.complete && !state.forced {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        CHANGED.wait_for(&mut state, remaining);
    }
    if state.complete {
        return;
    }
    drop(state);
    super::child_process::force_exit(1);
}

pub fn terminate(code: i32) -> ! {
    use std::io::Write;
    if crate::runtime::builtin::io::terminal::OS_RAW_ACTIVE.swap(false, Ordering::AcqRel) {
        if let Err(error) = crossterm::terminal::disable_raw_mode() {
            eprintln!("[XCX] Could not restore terminal mode: {error}");
        }
    }
    let _ = io::stdout().flush();
    let _ = io::stderr().flush();
    super::child_process::force_exit(code)
}
