use std::fs::{File, read_to_string};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub(super) fn xcx(source: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xcx"));
    command.arg(source).env_remove("XCX_IN_TEST_HARNESS");
    command
}

pub(super) struct FixtureProcess {
    child: Child,
    stdout: PathBuf,
    stderr: PathBuf,
}

#[derive(Debug)]
pub(super) struct FixtureOutput {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl FixtureProcess {
    pub fn spawn(mut command: Command, directory: &Path, label: &str) -> Self {
        let stdout = directory.join(format!("{label}.stdout.log"));
        let stderr = directory.join(format!("{label}.stderr.log"));
        let child = command
            .current_dir(directory)
            .stdin(Stdio::null())
            .stdout(File::create(&stdout).expect("create fixture stdout log"))
            .stderr(File::create(&stderr).expect("create fixture stderr log"))
            .spawn()
            .expect("start fixture process");
        Self { child, stdout, stderr }
    }

    pub fn try_wait(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().expect("poll fixture process")
    }

    pub fn streams(&self) -> (String, String) {
        (
            read_to_string(&self.stdout).expect("read fixture stdout"),
            read_to_string(&self.stderr).expect("read fixture stderr"),
        )
    }

    pub fn wait(mut self) -> FixtureOutput {
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = self.try_wait() {
                break status;
            }
            if Instant::now() >= deadline {
                panic!("fixture timed out after 30 seconds; logs: {:?}", self.streams());
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let (stdout, stderr) = self.streams();
        FixtureOutput { status, stdout, stderr }
    }
}

impl Drop for FixtureProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
