pub mod input;
pub mod terminal;

pub use input::*;
pub use terminal::*;

use std::cell::RefCell;
use std::io::{BufWriter, IsTerminal, Stdout, Write};
use std::sync::OnceLock;

thread_local! {
    pub static COMPILER_STDOUT: RefCell<BufWriter<Stdout>> = RefCell::new(BufWriter::with_capacity(64 * 1024, std::io::stdout()));
}

static STDOUT_FLUSH_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub fn eprint_buffered(s: &str) {
    eprintln!("{s}");
}

pub fn write_buffered(s: &str) {
    COMPILER_STDOUT.with(|buffered| {
        let mut b = buffered.borrow_mut();
        let _ = b.write_all(s.as_bytes());
        if terminal::OS_RAW_ACTIVE.load(std::sync::atomic::Ordering::Acquire) {
            let _guard = STDOUT_FLUSH_LOCK.lock();
            let _ = b.flush();
        }
    });
}

pub fn write_line_buffered(s: &str) {
    static STDOUT_IS_TTY: OnceLock<bool> = OnceLock::new();
    let erase_to_eol = *STDOUT_IS_TTY.get_or_init(|| std::io::stdout().is_terminal());
    write_buffered(s);
    write_buffered(if erase_to_eol { "\x1b[K\n" } else { "\n" });
}
pub fn flush_buffered() {
    COMPILER_STDOUT.with(|buffered| {
        let mut buf = buffered.borrow_mut();
        let _guard = STDOUT_FLUSH_LOCK.lock();
        let _ = buf.flush();
    });
}
