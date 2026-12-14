#[path = "common/artifacts.rs"]
mod artifacts;
#[cfg(unix)]
#[path = "terminal_input/pty.rs"]
mod pty;

use artifacts::ArtifactDirectory;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

struct RunningProgram(Child);

impl Drop for RunningProgram {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

fn next_line(lines: &Receiver<String>) -> String {
    lines.recv_timeout(Duration::from_secs(10)).expect("child output must arrive before input is supplied")
}

#[test]
fn child_prompt_is_live_input_is_inherited_and_captured_stdout_is_preserved() {
    let directory = ArtifactDirectory::new("terminal_input");
    fs::write(directory.join("terminal_input_child.xcx"), include_str!("fixtures/runtime/terminal_input_child.xcx")).unwrap();
    fs::write(directory.join("parent.xcx"), include_str!("fixtures/runtime/terminal_input_parent.xcx")).unwrap();

    for flags in [vec![], vec!["--no-jit"], vec!["--threshold=1", "--no-inline"], vec!["--no-jit", "--no-inline"]] {
        let mut program = RunningProgram(Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(&flags).arg("parent.xcx").current_dir(&*directory)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().unwrap());
        let mut input = program.0.stdin.take().unwrap();
        let stdout = program.0.stdout.take().unwrap();
        let mut stderr = program.0.stderr.take().unwrap();
        let (send, receive) = mpsc::channel();
        let out_reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if send.send(line.expect("read stdout")).is_err() {
                    break;
                }
            }
        });
        let err_reader = thread::spawn(move || {
            let mut diagnostics = String::new();
            stderr.read_to_string(&mut diagnostics).unwrap();
            diagnostics
        });
        assert_eq!(next_line(&receive), "PARENT_START", "{flags:?}");
        for _ in 0..3 {
            assert_eq!(next_line(&receive), "CHILD_READY", "{flags:?}");
            assert!(program.0.try_wait().unwrap().is_none(), "parent exited before input was supplied");
            input.write_all(b"terminal-check\n").unwrap();
            input.flush().unwrap();
            assert_eq!(next_line(&receive), "CHILD_RECEIVED", "{flags:?}");
        }
        assert_eq!(next_line(&receive), "PARENT_COMPLETE", "{flags:?}");
        drop(input);
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = program.0.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "parent did not exit after the child completed");
            thread::sleep(Duration::from_millis(10));
        };
        out_reader.join().unwrap();
        let diagnostics = err_reader.join().unwrap();
        assert!(status.success(), "{flags:?}: {diagnostics}");
        assert!(receive.try_iter().next().is_none(), "child output was printed more than once");
        assert!(diagnostics.is_empty(), "{flags:?}: {diagnostics}");
    }
    directory.complete();
}

#[test]
fn failed_child_keeps_its_output_and_false_result() {
    let directory = ArtifactDirectory::new("terminal_failure");
    fs::write(directory.join("terminal_failed_child.xcx"), include_str!("fixtures/runtime/terminal_failed_child.xcx")).unwrap();
    fs::write(directory.join("parent.xcx"), include_str!("fixtures/runtime/terminal_failed_parent.xcx")).unwrap();
    for flags in [vec!["--no-jit"], vec!["--threshold=1", "--no-inline"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx")).args(&flags)
            .arg("parent.xcx").current_dir(&*directory).output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert_eq!(stdout.matches("FAILED_CHILD_STDOUT").count(), 1, "{stdout}");
        assert_eq!(stdout.matches("CHILD_FAILURE_PRESERVED").count(), 1, "{stdout}");
        assert!(format!("{stdout}{stderr}").contains("FAILED_CHILD_DIAGNOSTIC"));
    }
    directory.complete();
}

#[test]
fn child_without_stdout_keeps_its_true_result() {
    let directory = ArtifactDirectory::new("terminal_empty");
    fs::write(directory.join("terminal_empty_child.xcx"), include_str!("fixtures/runtime/terminal_empty_child.xcx")).unwrap();
    fs::write(directory.join("parent.xcx"), include_str!("fixtures/runtime/terminal_empty_parent.xcx")).unwrap();
    for flags in [vec!["--no-jit"], vec!["--threshold=1", "--no-inline"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx")).args(&flags)
            .arg("parent.xcx").current_dir(&*directory).output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert_eq!(stdout, "EMPTY_CHILD_SUCCESS\n");
        assert!(stderr.is_empty(), "{stderr}");
    }
    directory.complete();
}
