use std::io;
use std::process::{Command, Output};

#[cfg(target_os = "macos")]
mod macos;
mod output;
#[cfg(unix)]
mod foreground;

pub fn execute(command: &mut Command) -> io::Result<Output> {
    platform::execute(command)
}

pub fn execute_terminal(command: &mut Command) -> io::Result<Output> {
    platform::execute_terminal(command)
}

pub fn force_exit(code: i32) -> ! {
    platform::force_exit(code)
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::{Child, Command, Output, Stdio};
    use std::sync::OnceLock;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    static JOB: OnceLock<io::Result<OwnedHandle>> = OnceLock::new();

    fn process_job() -> io::Result<&'static OwnedHandle> {
        match JOB.get_or_init(|| {
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = unsafe { OwnedHandle::from_raw_handle(handle) };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let configured = unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const _,
                    std::mem::size_of_val(&limits) as u32,
                )
            };
            if configured == 0 {
                return Err(io::Error::last_os_error());
            }
            let assigned = unsafe {
                AssignProcessToJobObject(job.as_raw_handle(), GetCurrentProcess())
            };
            if assigned == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }) {
            Ok(job) => Ok(job),
            Err(error) => Err(io::Error::new(error.kind(), error.to_string())),
        }
    }

    struct RunningChild(Child);

    impl Drop for RunningChild {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                if let Err(error) = self.0.kill() {
                    eprintln!("[XCX] Failed to terminate child process: {error}");
                }
            }
            if let Err(error) = self.0.wait() {
                eprintln!("[XCX] Failed to reap child process: {error}");
            }
        }
    }

    pub fn execute(command: &mut Command) -> io::Result<Output> {
        execute_with_output(command, false)
    }

    pub fn execute_terminal(command: &mut Command) -> io::Result<Output> {
        execute_with_output(command, true)
    }

    fn execute_with_output(command: &mut Command, streaming: bool) -> io::Result<Output> {
        process_job()?;
        if crate::vm::SHUTDOWN.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "process shutdown requested"));
        }
        if !streaming {
            return command.output();
        }
        let mut child = RunningChild(command.stdin(Stdio::inherit())
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?);
        let stdout = child.0.stdout.take().ok_or_else(|| io::Error::other("child stdout pipe is missing"))?;
        let stderr = child.0.stderr.take().ok_or_else(|| io::Error::other("child stderr pipe is missing"))?;
        let stdout_reader = std::thread::Builder::new().name("xcx-child-stdout".to_owned())
            .spawn(move || super::output::read(stdout, Some(super::output::Stream::Stdout)))?;
        let stderr_reader = match std::thread::Builder::new().name("xcx-child-stderr".to_owned())
            .spawn(move || super::output::read(stderr, Some(super::output::Stream::Stderr)))
        {
            Ok(reader) => reader,
            Err(error) => {
                drop(child);
                super::output::join(stdout_reader)?;
                return Err(error);
            }
        };
        let status = child.0.wait();
        drop(child);
        let stdout = super::output::join(stdout_reader);
        let stderr = super::output::join(stderr_reader);
        Ok(Output { status: status?, stdout: stdout?, stderr: stderr? })
    }

    pub fn force_exit(code: i32) -> ! {
        if let Some(Ok(job)) = JOB.get() {
            let terminated = unsafe { TerminateJobObject(job.as_raw_handle(), code as u32) };
            if terminated == 0 {
                eprintln!("[XCX] Failed to terminate process job: {}", io::Error::last_os_error());
            }
        }
        std::process::exit(code)
    }

    #[cfg(test)]
    mod tests {
        use super::{force_exit, process_job};
        use std::fs::OpenOptions;
        use std::os::windows::fs::OpenOptionsExt;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        const HELPER: &str = "runtime::child_process::platform::tests::job_descendant_helper";

        fn check_job_cleanup(forced: bool) {
            let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let directory = std::env::temp_dir().join(format!(
                "xcx-child-windows-{}-{unique}", std::process::id(),
            ));
            std::fs::create_dir(&directory).unwrap();
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", HELPER, "--nocapture"])
                .env("XCX_CHILD_TEST_ROLE", if forced { "forced" } else { "normal" })
                .env("XCX_CHILD_TEST_DIRECTORY", &directory)
                .output().unwrap();
            assert_eq!(output.status.code(), Some(if forced { 17 } else { 0 }),
                "{}", String::from_utf8_lossy(&output.stderr));
            assert!(directory.join("ready").is_file());
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match OpenOptions::new().read(true).write(true).share_mode(0)
                    .open(directory.join("lease"))
                {
                    Ok(lease) => {
                        drop(lease);
                        break;
                    }
                    Err(error) => {
                        assert!(Instant::now() < deadline, "descendant still holds its lease: {error}");
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
            }
            assert!(!directory.join("finished").exists());
            std::fs::remove_file(directory.join("ready")).unwrap();
            std::fs::remove_file(directory.join("lease")).unwrap();
            std::fs::remove_dir(directory).unwrap();
        }

        #[test]
        fn process_exit_terminates_job_descendants() {
            check_job_cleanup(false);
        }

        #[test]
        fn forced_exit_terminates_job_descendants() {
            check_job_cleanup(true);
        }

        #[test]
        #[ignore = "subprocess fixture"]
        fn job_descendant_helper() {
            let directory = std::path::PathBuf::from(std::env::var_os("XCX_CHILD_TEST_DIRECTORY").unwrap());
            let role = std::env::var("XCX_CHILD_TEST_ROLE").unwrap();
            if role == "child" {
                let lease = OpenOptions::new().create(true).truncate(false).read(true).write(true)
                    .share_mode(0).open(directory.join("lease")).unwrap();
                std::fs::write(directory.join("ready"), b"ready").unwrap();
                std::thread::sleep(Duration::from_secs(10));
                std::fs::write(directory.join("finished"), b"finished").unwrap();
                drop(lease);
                return;
            }
            assert!(role == "normal" || role == "forced");
            process_job().unwrap();
            let _child = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", HELPER, "--nocapture"])
                .env("XCX_CHILD_TEST_ROLE", "child")
                .env("XCX_CHILD_TEST_DIRECTORY", &directory)
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn().unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !directory.join("ready").is_file() {
                assert!(Instant::now() < deadline, "descendant did not acquire its lease");
                std::thread::sleep(Duration::from_millis(10));
            }
            if role == "forced" {
                force_exit(17);
            }
            std::process::exit(0);
        }
    }
}

#[cfg(unix)]
mod platform {
    use parking_lot::Mutex;
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, ExitStatus, Output, Stdio};
    use std::sync::{Arc, Weak};
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    static GROUPS: Mutex<Vec<Weak<ProcessGroup>>> = Mutex::new(Vec::new());

    struct ProcessGroup {
        child: Mutex<Option<Child>>,
        live_id: Mutex<Option<u32>>,
    }

    impl ProcessGroup {
        fn kill(&self) -> io::Result<()> {
            let live_id = self.live_id.lock();
            match *live_id {
                Some(id) => kill_group(id),
                None => Ok(()),
            }
        }

        fn exited(&self) -> io::Result<bool> {
            let child = self.child.lock();
            let child = child.as_ref().ok_or_else(|| {
                io::Error::new(io::ErrorKind::BrokenPipe, "child process was already reaped")
            })?;
            let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
            let result = unsafe {
                libc::waitid(
                    libc::P_PID,
                    child.id() as libc::id_t,
                    info.as_mut_ptr(),
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            if result != 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    return Ok(false);
                }
                return Err(error);
            }
            let info = unsafe { info.assume_init() };
            Ok(info.si_signo != 0)
        }

        fn finish(&self) -> io::Result<ExitStatus> {
            let mut child = self.child.lock();
            let process = child.as_mut().ok_or_else(|| {
                io::Error::new(io::ErrorKind::BrokenPipe, "child process was already reaped")
            })?;
            {
                let mut live_id = self.live_id.lock();
                if let Some(id) = *live_id {
                    kill_group(id)?;
                    *live_id = None;
                }
            }
            let status = process.wait()?;
            child.take();
            Ok(status)
        }
    }

    impl Drop for ProcessGroup {
        fn drop(&mut self) {
            if let Some(mut child) = self.child.get_mut().take() {
                if let Some(id) = self.live_id.get_mut().take() {
                    if let Err(error) = kill_group(id) {
                        eprintln!("[XCX] Failed to terminate child process group: {error}");
                        return;
                    }
                }
                if let Err(error) = child.wait() {
                    eprintln!("[XCX] Failed to reap child process: {error}");
                }
            }
        }
    }

    fn kill_group(id: u32) -> io::Result<()> {
        let id = id as libc::pid_t;
        let result = unsafe { libc::kill(-id, libc::SIGKILL) };
        if result == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(()),
            #[cfg(target_os = "macos")]
            Some(libc::EPERM) if super::macos::group_is_exited(id)? => Ok(()),
            _ => Err(error),
        }
    }

    pub fn execute(command: &mut Command) -> io::Result<Output> {
        execute_with_output(command, false)
    }

    pub fn execute_terminal(command: &mut Command) -> io::Result<Output> {
        execute_with_output(command, true)
    }

    fn execute_with_output(command: &mut Command, streaming: bool) -> io::Result<Output> {
        let group = {
            let mut groups = GROUPS.lock();
            if crate::vm::SHUTDOWN.load(Ordering::Acquire) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "process shutdown requested"));
            }
            command
                .process_group(0)
                .stdin(if streaming { Stdio::inherit() } else { Stdio::null() })
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let child = command.spawn()?;
            let id = child.id();
            let group = Arc::new(ProcessGroup {
                child: Mutex::new(Some(child)),
                live_id: Mutex::new(Some(id)),
            });
            groups.retain(|entry| entry.strong_count() != 0);
            groups.push(Arc::downgrade(&group));
            group
        };
        let mut foreground = if streaming {
            super::foreground::Foreground::claim(group.child.lock().as_ref().unwrap().id())?
        } else {
            None
        };
        let (stdout, stderr) = {
            let mut child = group.child.lock();
            let child = child.as_mut().ok_or_else(|| {
                io::Error::new(io::ErrorKind::BrokenPipe, "child process was already reaped")
            })?;
            let stdout = child.stdout.take().ok_or_else(|| {
                io::Error::new(io::ErrorKind::BrokenPipe, "child stdout pipe is missing")
            })?;
            let stderr = child.stderr.take().ok_or_else(|| {
                io::Error::new(io::ErrorKind::BrokenPipe, "child stderr pipe is missing")
            })?;
            (stdout, stderr)
        };
        let stdout_reader = std::thread::Builder::new()
            .name("xcx-child-stdout".to_owned())
            .spawn(move || super::output::read(stdout, streaming.then_some(super::output::Stream::Stdout)))?;
        let stderr_reader = match std::thread::Builder::new()
            .name("xcx-child-stderr".to_owned())
            .spawn(move || super::output::read(stderr, streaming.then_some(super::output::Stream::Stderr)))
        {
            Ok(reader) => reader,
            Err(error) => {
                group.finish()?;
                super::output::join(stdout_reader)?;
                return Err(error);
            }
        };
        let wait_result = loop {
            if crate::vm::SHUTDOWN.load(Ordering::Acquire) {
                break Err(io::Error::new(io::ErrorKind::Interrupted, "process shutdown requested"));
            }
            match group.exited() {
                Ok(true) => break Ok(()),
                Ok(false) => std::thread::sleep(Duration::from_millis(10)),
                Err(error) => break Err(error),
            }
        };
        let status = group.finish()?;
        let restored = foreground.as_mut().map_or(Ok(()), |terminal| terminal.restore());
        let stdout = super::output::join(stdout_reader);
        let stderr = super::output::join(stderr_reader);
        wait_result?;
        restored?;
        Ok(Output { status, stdout: stdout?, stderr: stderr? })
    }

    pub fn force_exit(code: i32) -> ! {
        let groups: Vec<_> = GROUPS.lock().iter().filter_map(Weak::upgrade).collect();
        for group in &groups {
            if let Err(error) = group.kill() {
                eprintln!("[XCX] Failed to terminate child process group: {error}");
            }
        }
        std::process::exit(code)
    }

    #[cfg(test)]
    mod tests {
        use super::execute;
        use std::fs::OpenOptions;
        use std::os::fd::AsRawFd;
        use std::process::Command;
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        const HELPER: &str = "runtime::child_process::platform::tests::descendant_lock_helper";

        #[test]
        fn residual_group_member_is_terminated_before_its_natural_exit() {
            let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let directory = std::env::temp_dir().join(format!(
                "xcx-child-unix-{}-{unique}", std::process::id(),
            ));
            std::fs::create_dir(&directory).unwrap();
            let mut command = Command::new(std::env::current_exe().unwrap());
            command.args(["--ignored", "--exact", HELPER, "--nocapture"])
                .env("XCX_CHILD_TEST_ROLE", "parent")
                .env("XCX_CHILD_TEST_DIRECTORY", &directory);
            let output = execute(&mut command).unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            assert!(directory.join("ready").is_file());
            assert!(!directory.join("finished").exists());
            let lease = OpenOptions::new().read(true).write(true)
                .open(directory.join("lease")).unwrap();
            assert_eq!(unsafe { libc::flock(lease.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
            drop(lease);
            std::fs::remove_file(directory.join("ready")).unwrap();
            std::fs::remove_file(directory.join("lease")).unwrap();
            std::fs::remove_dir(directory).unwrap();
        }

        #[test]
        #[ignore = "subprocess fixture"]
        fn descendant_lock_helper() {
            let directory = std::path::PathBuf::from(std::env::var_os("XCX_CHILD_TEST_DIRECTORY").unwrap());
            let role = std::env::var("XCX_CHILD_TEST_ROLE").unwrap();
            if role == "child" {
                let lease = OpenOptions::new().create(true).truncate(false).read(true).write(true)
                    .open(directory.join("lease")).unwrap();
                assert_eq!(unsafe { libc::flock(lease.as_raw_fd(), libc::LOCK_EX) }, 0);
                std::fs::write(directory.join("ready"), b"ready").unwrap();
                std::thread::sleep(Duration::from_secs(10));
                std::fs::write(directory.join("finished"), b"finished").unwrap();
                drop(lease);
                return;
            }
            assert_eq!(role, "parent");
            let _child = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", HELPER, "--nocapture"])
                .env("XCX_CHILD_TEST_ROLE", "child")
                .env("XCX_CHILD_TEST_DIRECTORY", &directory)
                .spawn().unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !directory.join("ready").is_file() {
                assert!(Instant::now() < deadline, "descendant did not acquire its lease");
                std::thread::sleep(Duration::from_millis(10));
            }
            std::process::exit(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::execute;
    use std::process::Command;

    #[test]
    fn shell_capture_preserves_both_streams_and_nonzero_status() {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/C", "(echo stdout)&(echo stderr 1>&2)&exit /b 7"]);
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", "printf stdout; printf stderr >&2; exit 7"]);
            command
        };
        let output = execute(&mut command).unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "stdout");
        assert_eq!(String::from_utf8(output.stderr).unwrap().trim(), "stderr");
    }
}
