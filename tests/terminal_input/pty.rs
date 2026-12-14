use super::{ArtifactDirectory, RunningProgram};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::FromRawFd;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn terminal_foreground_moves_to_child_and_returns_to_parent() {
    check_terminal_input(false);
}

#[test]
fn normal_mode_restores_terminal_input_before_spawning_a_child() {
    check_terminal_input(true);
}

fn check_terminal_input(restore_mode: bool) {
    let directory = ArtifactDirectory::new("terminal_foreground");
    fs::write(directory.join("terminal_input_child.xcx"), include_str!("../fixtures/runtime/terminal_input_child.xcx")).unwrap();
    fs::write(directory.join("terminal_tty_parent.xcx"), include_str!("../fixtures/runtime/terminal_tty_parent.xcx")).unwrap();
    let parent = if restore_mode {
        include_str!("../fixtures/runtime/terminal_normal_parent.xcx")
    } else {
        include_str!("../fixtures/runtime/terminal_tty_parent.xcx")
    };
    fs::write(directory.join("parent.xcx"), parent).unwrap();
    for flags in [vec!["--no-jit"], vec!["--threshold=1", "--no-inline"]] {
        let mut master = -1;
        let mut slave = -1;
        let opened = unsafe {
            libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
        };
        assert_eq!(opened, 0, "open PTY: {}", std::io::Error::last_os_error());
        let mut input = unsafe { File::from_raw_fd(master) };
        let terminal = unsafe { File::from_raw_fd(slave) };
        {
            use std::os::fd::AsRawFd;
            let mut mode = unsafe { std::mem::zeroed() };
            assert_eq!(unsafe { libc::tcgetattr(terminal.as_raw_fd(), &mut mode) }, 0);
            mode.c_lflag |= libc::TOSTOP;
            assert_eq!(unsafe { libc::tcsetattr(terminal.as_raw_fd(), libc::TCSANOW, &mode) }, 0);
        }
        let output = input.try_clone().unwrap();
        let mode_probe = terminal.try_clone().unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_xcx"));
        command.args(&flags).arg("parent.xcx").current_dir(&*directory)
            .stdin(terminal.try_clone().unwrap()).stdout(terminal.try_clone().unwrap()).stderr(terminal);
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 || libc::ioctl(libc::STDIN_FILENO, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut program = RunningProgram(command.spawn().unwrap());
        drop(command);
        let (send, receive) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if send.send(line).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.raw_os_error() == Some(libc::EIO) => break,
                    Err(error) => panic!("PTY read failed: {error}"),
                }
            }
        });
        for (prompt, response) in [("CHILD_READY", b"terminal-check\n".as_slice()), ("PARENT_INPUT_READY", b"parent-check\n".as_slice())] {
            loop {
                let line = receive.recv_timeout(Duration::from_secs(10)).expect("terminal prompt did not arrive");
                if line.contains(prompt) {
                    break;
                }
            }
            if restore_mode {
                use std::os::fd::AsRawFd;
                let mut mode = unsafe { std::mem::zeroed() };
                assert_eq!(unsafe { libc::tcgetattr(mode_probe.as_raw_fd(), &mut mode) }, 0);
                assert_ne!(mode.c_lflag & libc::ICANON, 0, "normal mode must restore line input");
                assert_ne!(mode.c_lflag & libc::ECHO, 0, "normal mode must restore input echo");
            }
            assert!(program.0.try_wait().unwrap().is_none(), "process exited before terminal input");
            input.write_all(response).unwrap();
            input.flush().unwrap();
        }
        loop {
            let line = receive.recv_timeout(Duration::from_secs(10)).expect("parent did not regain terminal input");
            if line.contains("TERMINAL_RESTORED") {
                break;
            }
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = program.0.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "PTY parent did not exit");
            thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success(), "{flags:?}: {status}");
        drop(mode_probe);
        drop(input);
        reader.join().unwrap();
    }
    directory.complete();
}
