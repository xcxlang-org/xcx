const XCX: &str = env!("CARGO_BIN_EXE_xcx");

#[test]
fn invalid_shutdown_grace_fails_before_running_a_program() {
    for value in ["invalid", "-1"] {
        let output = std::process::Command::new(XCX)
            .env("XCX_SHUTDOWN_GRACE_MS", value)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("run XCX with invalid shutdown grace");
        assert!(!output.status.success(), "invalid grace was accepted: {value}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("XCX_SHUTDOWN_GRACE_MS"),
            "missing configuration diagnostic: {:?}",
            output
        );
    }
}

#[cfg(unix)]
mod unix {
    use super::XCX;
    use std::fs::{self, File, OpenOptions};
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    static NEXT_AREA: AtomicU64 = AtomicU64::new(0);

    struct Area {
        path: PathBuf,
    }

    impl Area {
        fn new() -> Self {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join("runtime_shutdown");
            fs::create_dir_all(&root).expect("create shutdown test root");
            loop {
                let id = NEXT_AREA.fetch_add(1, Ordering::Relaxed);
                let path = root.join(format!("{}-{id}", std::process::id()));
                match fs::create_dir(&path) {
                    Ok(()) => return Self { path },
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => panic!("create isolated shutdown test directory: {error}"),
                }
            }
        }

        fn create(&self, name: &str, contents: &str) {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.path.join(name))
                .expect("create new isolated fixture");
            file.write_all(contents.as_bytes()).expect("write isolated fixture");
        }

        fn wait_for_file(&self, name: &str, child: &mut Program) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if fs::metadata(self.path.join(name))
                    .map(|metadata| metadata.is_file() && metadata.len() > 0)
                    .unwrap_or(false)
                {
                    return;
                }
                if let Some(status) = child.child.try_wait().expect("poll fixture process") {
                    panic!("fixture exited before {name}: {status}\n{}", child.logs());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("fixture did not create {name}\n{}", child.logs());
        }
    }

    impl Drop for Area {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct Program {
        child: Child,
        area: PathBuf,
    }

    impl Program {
        fn spawn(area: &Area, source: &str, grace_ms: u64, flags: &[&str]) -> Self {
            area.create("app.xcx", source);
            let stdout = File::create(area.path.join("stdout.log")).expect("create stdout log");
            let stderr = File::create(area.path.join("stderr.log")).expect("create stderr log");
            let child = Command::new(XCX)
                .arg("app.xcx")
                .args(flags)
                .current_dir(&area.path)
                .env("XCX_SHUTDOWN_GRACE_MS", grace_ms.to_string())
                .env_remove("XCX_WATCHDOG_DEBUG")
                .stdin(Stdio::null())
                .stdout(Stdio::from(stdout))
                .stderr(Stdio::from(stderr))
                .spawn()
                .expect("start shutdown fixture");
            Self { child, area: area.path.clone() }
        }

        fn signal(&self) {
            let pid = i32::try_from(self.child.id()).expect("fixture PID fits native PID type");
            assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0, "send SIGTERM: {}", std::io::Error::last_os_error());
        }

        fn wait(&mut self, timeout: Duration) -> ExitStatus {
            let deadline = Instant::now() + timeout;
            loop {
                if let Some(status) = self.child.try_wait().expect("poll fixture exit") {
                    return status;
                }
                assert!(Instant::now() < deadline, "shutdown exceeded {timeout:?}\n{}", self.logs());
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn wait_for_shutdown_message(&mut self) {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if self.logs().contains("Shutdown requested") {
                    return;
                }
                assert!(self.child.try_wait().expect("poll signalled fixture").is_none(), "fixture exited before handling first signal\n{}", self.logs());
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("first signal was not observed\n{}", self.logs());
        }

        fn logs(&self) -> String {
            format!(
                "stdout:\n{}\nstderr:\n{}",
                fs::read_to_string(self.area.join("stdout.log")).unwrap_or_default(),
                fs::read_to_string(self.area.join("stderr.log")).unwrap_or_default()
            )
        }
    }

    impl Drop for Program {
        fn drop(&mut self) {
            if self.child.try_wait().ok().flatten().is_none() {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    fn free_port() -> u16 {
        TcpListener::bind(("127.0.0.1", 0))
            .expect("allocate local test port")
            .local_addr()
            .expect("read allocated port")
            .port()
    }

    fn connect(port: u16) -> std::io::Result<TcpStream> {
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        let stream = TcpStream::connect_timeout(&address, Duration::from_millis(100))?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        Ok(stream)
    }

    fn start_request(port: u16, path: &str) -> TcpStream {
        let mut stream = connect(port).expect("connect HTTP request");
        write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .expect("send HTTP request");
        stream
    }

    fn response(mut stream: TcpStream) -> String {
        let mut body = String::new();
        stream.read_to_string(&mut body).expect("read HTTP response");
        body
    }

    fn assert_ok(response: &str) {
        assert_eq!(response.split_whitespace().nth(1), Some("200"), "{response}");
    }

    fn wait_ready(port: u16, child: &mut Program) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(status) = child.child.try_wait().expect("poll server readiness") {
                panic!("server exited during startup: {status}\n{}", child.logs());
            }
            if let Ok(mut stream) = connect(port) {
                write!(stream, "GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                    .expect("send readiness request");
                assert_ok(&response(stream));
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("server was not ready\n{}", child.logs());
    }

    fn wait_listener_closed(port: u16) {
        let deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < deadline {
            match connect(port) {
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => return,
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {},
                Err(error) => panic!("unexpected listener probe failure: {error}"),
                Ok(_) => {}
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("listener still accepts new connections after shutdown request");
    }

    fn server_source(port: u16, setup: &str, work: &str) -> String {
        server_source_workers(port, setup, work, 1)
    }

    fn server_source_workers(port: u16, setup: &str, work: &str, workers: u32) -> String {
        r#"
@SETUP@

fiber health(json: req -> json) {
    yield net.respond(200, <<< {"ready": true} >>>);
    return <<< {} >>>;
}

fiber work(json: req -> json) {
@WORK@
    yield net.respond(200, <<< {"work": true} >>>);
    return <<< {} >>>;
}

fiber queued(json: req -> json) {
    store.write("queued.started", "yes");
    yield net.respond(200, <<< {"queued": true} >>>);
    return <<< {} >>>;
}

serve: service {
    host = "127.0.0.1",
    port = @PORT@,
    workers = @WORKERS@,
    routes = ["GET /health" :: health, "GET /work" :: work,
              "GET /queued" :: queued, "POST /work" :: work,
              "GET /first" :: work, "GET /second" :: work]
}
"#
            .replace("@SETUP@", setup)
            .replace("@WORK@", work)
            .replace("@PORT@", &port.to_string())
            .replace("@WORKERS@", &workers.to_string())
    }

    fn gate() -> &'static str {
        r#"
    store.write("started", "yes");
    while (store.exists("release") == false) do
        @wait 5;
    end
"#
    }

    fn database_setup() -> &'static str {
        r#"
database: app { engine = "sqlite", path = "state.db" }
yield app.exec("CREATE TABLE entries (value INTEGER NOT NULL)");
"#
    }

    fn database_state(area: &Area, expected_rows: i64) {
        let connection = rusqlite::Connection::open(area.path.join("state.db"))
            .expect("open database after shutdown");
        let rows: i64 = connection.query_row("SELECT COUNT(*) FROM entries", [], |row| row.get(0))
            .expect("read transaction outcome");
        assert_eq!(rows, expected_rows);
        let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .expect("check database integrity");
        assert_eq!(integrity, "ok");
    }

    fn assert_initial_grace(child: &mut Program) {
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            child.child.try_wait().expect("poll initial drain grace").is_none(),
            "process exited inside its initial drain grace\n{}",
            child.logs()
        );
    }

    fn process_running(pid: i32) -> bool {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH);
        }
        #[cfg(target_os = "linux")]
        if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
            if let Some(rest) = stat.rsplit_once(')').map(|(_, rest)| rest.trim_start()) {
                if rest.starts_with('Z') || rest.starts_with('X') {
                    return false;
                }
            }
        }
        true
    }

    fn assert_process_stopped(pid: i32) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if !process_running(pid) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("owned child process {pid} remains running after shutdown");
    }

    #[test]
    fn idle_server_sigterm_closes_listener_and_exits_cleanly() {
        let area = Area::new();
        let port = free_port();
        let mut child = Program::spawn(&area, &server_source(port, "", ""), 500, &[]);
        wait_ready(port, &mut child);
        child.signal();
        let status = child.wait(Duration::from_secs(3));
        assert!(status.success(), "idle shutdown failed: {status}\n{}", child.logs());
        assert!(connect(port).is_err(), "listener remains open after process exit");
    }

    #[test]
    fn admitted_and_queued_requests_finish_while_new_admission_stops() {
        let area = Area::new();
        let port = free_port();
        let mut child = Program::spawn(&area, &server_source(port, "", gate()), 500, &[]);
        wait_ready(port, &mut child);
        let active = start_request(port, "/work");
        area.wait_for_file("started", &mut child);
        let queued = start_request(port, "/queued");
        std::thread::sleep(Duration::from_millis(250));
        assert!(!area.path.join("queued.started").exists(), "second request was not queued");
        child.signal();
        wait_listener_closed(port);
        area.create("release", "yes");
        assert_ok(&response(active));
        assert_ok(&response(queued));
        assert!(area.path.join("queued.started").exists());
        let status = child.wait(Duration::from_secs(3));
        assert!(status.success(), "drain failed: {status}\n{}", child.logs());
    }

    #[test]
    fn pooled_admitted_requests_finish_with_independent_start_markers() {
        let area = Area::new();
        let port = free_port();
        let work = r#"
    s: request_path;
    req.bind("path", request_path);
    if (request_path == "/first") then
        store.write("first.started", "yes");
    else
        store.write("second.started", "yes");
    end
    while (store.exists("release") == false) do
        @wait 5;
    end
"#;
        let source = server_source_workers(port, "", work, 2);
        let mut child = Program::spawn(&area, &source, 500, &[]);
        wait_ready(port, &mut child);
        let first = start_request(port, "/first");
        let second = start_request(port, "/second");
        area.wait_for_file("first.started", &mut child);
        area.wait_for_file("second.started", &mut child);
        child.signal();
        wait_listener_closed(port);
        area.create("release", "yes");
        assert_ok(&response(first));
        assert_ok(&response(second));
        let status = child.wait(Duration::from_secs(3));
        assert!(status.success(), "pooled drain failed: {status}\n{}", child.logs());
    }

    #[test]
    fn admitted_sqlite_transaction_commits_during_drain() {
        let area = Area::new();
        let port = free_port();
        let work = format!(
            "app.begin();\nyield app.exec(\"INSERT INTO entries VALUES (1)\");\n{}\napp.commit();",
            gate()
        );
        let mut child = Program::spawn(&area, &server_source(port, database_setup(), &work), 500, &[]);
        wait_ready(port, &mut child);
        let active = start_request(port, "/work");
        area.wait_for_file("started", &mut child);
        database_state(&area, 0);
        child.signal();
        wait_listener_closed(port);
        area.create("release", "yes");
        assert_ok(&response(active));
        let status = child.wait(Duration::from_secs(3));
        assert!(status.success(), "transaction drain failed: {status}\n{}", child.logs());
        database_state(&area, 1);
    }

    #[test]
    fn forced_shutdown_rolls_back_sqlite_and_preserves_integrity() {
        let area = Area::new();
        let port = free_port();
        let work = r#"
    app.begin();
    yield app.exec("INSERT INTO entries VALUES (1)");
    store.write("started", "yes");
    @wait 60000;
    app.commit();
"#;
        let mut child = Program::spawn(&area, &server_source(port, database_setup(), work), 100, &[]);
        wait_ready(port, &mut child);
        let _active = start_request(port, "/work");
        area.wait_for_file("started", &mut child);
        database_state(&area, 0);
        child.signal();
        assert_initial_grace(&mut child);
        let status = child.wait(Duration::from_secs(8));
        assert!(!status.success(), "deadline shutdown claimed success\n{}", child.logs());
        database_state(&area, 0);
    }

    fn check_cpu_loop_shutdown(flags: &[&str], timeout: Duration) {
        let area = Area::new();
        let source = r#"
store.write("started", "yes");
i: counter = 0;
while (true) do
    counter = counter + 1;
end
"#;
        let mut child = Program::spawn(&area, source, 100, flags);
        area.wait_for_file("started", &mut child);
        child.signal();
        let status = child.wait(timeout);
        assert!(!status.success(), "terminated CPU work claimed success: {flags:?}\n{}", child.logs());
    }

    #[test]
    fn jit_cpu_loop_has_a_bounded_nonzero_shutdown() {
        check_cpu_loop_shutdown(&[], Duration::from_secs(7));
    }

    #[test]
    fn interpreter_cpu_loop_observes_cooperative_shutdown() {
        check_cpu_loop_shutdown(&["--no-jit"], Duration::from_secs(3));
    }

    #[test]
    fn stalled_request_body_cannot_outlive_shutdown_deadline() {
        let area = Area::new();
        let port = free_port();
        let mut child = Program::spawn(&area, &server_source(port, "", ""), 100, &[]);
        wait_ready(port, &mut child);
        let mut stream = connect(port).expect("connect stalled request");
        stream.write_all(b"POST /work HTTP/1.1\r\nHost: localhost\r\nContent-Length: 100\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n")
            .expect("send stalled request headers");
        let mut interim = Vec::new();
        while !interim.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).expect("read 100-continue acknowledgment");
            interim.push(byte[0]);
            assert!(interim.len() < 4096, "oversized interim HTTP response");
        }
        assert_eq!(String::from_utf8_lossy(&interim).split_whitespace().nth(1), Some("100"));
        stream.write_all(b"x").expect("send incomplete body");
        child.signal();
        assert_initial_grace(&mut child);
        let status = child.wait(Duration::from_secs(8));
        assert!(!status.success(), "stalled-body cancellation claimed success\n{}", child.logs());
    }

    #[test]
    fn shutdown_terminates_owned_shell_and_grandchild() {
        let area = Area::new();
        let port = free_port();
        let work = r#"
    .terminal !run "echo $$ > child.pid; sleep 12 & echo $! > grandchild.pid; wait";
"#;
        let mut child = Program::spawn(&area, &server_source(port, "", work), 100, &[]);
        wait_ready(port, &mut child);
        let _active = start_request(port, "/work");
        area.wait_for_file("child.pid", &mut child);
        area.wait_for_file("grandchild.pid", &mut child);
        let shell: i32 = fs::read_to_string(area.path.join("child.pid")).expect("read shell PID")
            .trim().parse().expect("parse shell PID");
        let grandchild: i32 = fs::read_to_string(area.path.join("grandchild.pid")).expect("read grandchild PID")
            .trim().parse().expect("parse grandchild PID");
        assert!(shell > 1 && grandchild > 1 && shell != grandchild);
        assert!(process_running(shell) && process_running(grandchild));
        child.signal();
        let status = child.wait(Duration::from_secs(8));
        assert!(!status.success(), "cancelled child work claimed success\n{}", child.logs());
        assert_process_stopped(shell);
        assert_process_stopped(grandchild);
    }

    #[test]
    fn second_signal_escalates_without_waiting_for_cancellation_deadline() {
        let area = Area::new();
        let port = free_port();
        let work = "store.write(\"started\", \"yes\");\n@wait 60000;";
        let mut child = Program::spawn(&area, &server_source(port, "", work), 500, &[]);
        wait_ready(port, &mut child);
        let _active = start_request(port, "/work");
        area.wait_for_file("started", &mut child);
        child.signal();
        child.wait_for_shutdown_message();
        child.signal();
        let status = child.wait(Duration::from_secs(2));
        assert!(!status.success(), "second-signal escalation claimed success\n{}", child.logs());
    }
}
