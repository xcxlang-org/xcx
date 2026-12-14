//! RAM guards for the JIT frame-teardown leak class: a JIT-compiled frame
//! takes ownership of its arguments (the interpreter path releases every
//! slot), so an argument the body never reads must still be released at
//! return. Guards assert private-memory growth deltas — never wall-clock
//! thresholds — so they hold on any hardware.

#[path = "common/mod.rs"]
pub mod common;

#[cfg(windows)]
mod windows_guard {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::Child;
    use std::time::{Duration, Instant};

    /// Sink program with a fresh ~4 KB json argument per call; `iters` is the
    /// call count. Both variants share the identical body so the peak-memory
    /// ratio compares like with like.
    fn sink_source(iters: u32) -> String {
        let pad = "x".repeat(4096);
        if iters == 1 {
            format!(
                r#"
func sink(json: x -> i) {{
    return 7;
}}
json: keep <<< {{"pad":"{pad}"}} >>>;
>! s(sink(keep));
"#
            )
        } else {
            format!(
                r#"
func sink(json: x -> i) {{
    return 7;
}}
i: k = 0;
i: acc = 0;
while (k < {iters}) do
    acc = acc + sink(<<< {{"pad":"{pad}"}} >>>);
    k = k + 1;
end
>! s(acc);
"#
            )
        }
    }

    pub const SERVE_HANDLER: &str = r#"
fiber handle_req(json: req -> json) {
    yield net.respond(200, "ok");
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = 39471,
    workers = 1,
    routes = [
        "*" :: handle_req
    ]
}
"#;

    #[repr(C)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(
            process: *mut core::ffi::c_void,
            counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }

    fn private_mb(child: &Child) -> u64 {
        use std::os::windows::io::AsRawHandle;

        let handle_usize = child.as_raw_handle() as usize;
        let mut pmc = ProcessMemoryCountersEx {
            cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
            page_fault_count: 0,
            peak_working_set_size: 0,
            working_set_size: 0,
            quota_peak_paged_pool_usage: 0,
            quota_paged_pool_usage: 0,
            quota_non_paged_pool_usage: 0,
            pagefile_usage: 0,
            peak_pagefile_usage: 0,
            private_usage: 0,
        };
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                handle_usize as *mut core::ffi::c_void,
                &mut pmc,
                pmc.cb,
            )
        };
        assert!(ok != 0, "K32GetProcessMemoryInfo failed");
        (pmc.private_usage / (1024 * 1024)) as u64
    }

    fn peak_private_mb_sampled(child: &mut Child) -> u64 {
        let mut peak_mb: u64 = 0;
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            match child.try_wait().expect("poll child") {
                Some(_status) => break,
                None => {
                    let mb = private_mb(child);
                    if mb > peak_mb {
                        peak_mb = mb;
                    }
                    if Instant::now() > deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        panic!("RAM guard program timed out");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
        peak_mb
    }

    fn spawn_run(name: &str, source: &str) -> Child {
        let file = crate::common::write_source(name, source);
        std::process::Command::new(crate::common::EXE)
            .arg(&file)
            .current_dir(file.parent().unwrap())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn RAM guard program")
    }

    fn spawn_run_args(name: &str, source: &str, extra: &[&str]) -> Child {
        let file = crate::common::write_source(name, source);
        std::process::Command::new(crate::common::EXE)
            .args(extra)
            .arg(&file)
            .current_dir(file.parent().unwrap())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn RAM guard program")
    }

    /// Serve guards run one at a time so memory measurements never share the
    /// machine with another guard's load.
    static SERVE_GUARD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Drives `requests` keep-alive GETs against a freshly spawned server and
    /// returns (growth after the load, further growth across two settle
    /// samples). The caller owns the leak verdict.
    fn serve_load_growth(
        name: &str,
        source: &str,
        extra_args: &[&str],
        port: u16,
        requests: usize,
        body_must_contain: &str,
    ) -> (u64, u64) {
        let _guard = SERVE_GUARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut server = spawn_run_args(name, source, extra_args);

        let addr = format!("127.0.0.1:{}", port);
        let connect_deadline = Instant::now() + Duration::from_secs(30);
        let conn = loop {
            match std::net::TcpStream::connect(&addr) {
                Ok(c) => break c,
                Err(_) => {
                    if server.try_wait().expect("poll server").is_some() {
                        let _ = server.kill();
                        let _ = server.wait();
                        panic!("serve RAM guard {name}: server exited before accepting");
                    }
                    if Instant::now() > connect_deadline {
                        let _ = server.kill();
                        let _ = server.wait();
                        panic!("serve RAM guard {name}: server never accepted");
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };
        let mut writer = conn.try_clone().expect("clone stream");
        let mut reader = BufReader::new(conn);

        let settled = private_mb(&server);

        for i in 0..requests {
            let req = format!(
                "GET /posts/{} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: keep-alive\r\n\r\n",
                i % 97
            );
            writer.write_all(req.as_bytes()).expect("write request");
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("read response head");
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push_str(&line);
            }
            let mut body_len = 0usize;
            for line in head.lines() {
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    body_len = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; body_len];
            if body_len > 0 {
                reader.read_exact(&mut body).expect("read response body");
            }
            let ok =
                head.starts_with("HTTP/1.1 200") && String::from_utf8_lossy(&body).contains(body_must_contain);
            assert!(
                ok,
                "serve RAM guard {name}: request {} answered unexpectedly: {:?}",
                i,
                head.lines().next().unwrap_or("")
            );
        }

        std::thread::sleep(Duration::from_millis(5000));
        let after = private_mb(&server);
        std::thread::sleep(Duration::from_millis(5000));
        let after_settled = private_mb(&server);

        let _ = server.kill();
        let _ = server.wait();

        let growth = after.saturating_sub(settled);
        let drift = after_settled.saturating_sub(after);
        (growth, drift)
    }

    /// The phase-2 class: a JIT-compiled handler that READS its `req`
    /// parameter (bind + response built from it) leaked ~0.3 KB/request
    /// through return-value and frame ownership. 100000 requests must stay
    /// within the allocator's settling envelope.
    #[test]
    fn serve_echo_handler_jit_memory_flat() {
        const ECHO: &str = r#"
fiber handle_any(json: req -> json) {
    s: path;
    req.bind("path", path);
    yield net.respond(200, "{\"path\":\"" + path + "\"}");
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = 39473,
    workers = 1,
    routes = [
        "*" :: handle_any
    ]
}
"#;
        let (growth, drift) =
            serve_load_growth("ram_serve_echo_jit", ECHO, &[], 39473, 100000, "\"path\"");
        assert!(
            growth <= 25,
            "JIT echo handler grew {growth} MB across 100000 requests — the \
             phase-2 JIT serve leak is back"
        );
        assert!(
            drift <= 3,
            "JIT echo handler kept growing after the load stopped (+{drift} MB in 5 s)"
        );
    }

    /// The phase-1 class: the interpreted serve path (executor stack pool,
    /// handler return values) leaked under load before the pool landed.
    /// Same echo program, `--no-jit`.
    #[test]
    fn serve_echo_handler_nojit_memory_flat() {
        const ECHO: &str = r#"
fiber handle_any(json: req -> json) {
    s: path;
    req.bind("path", path);
    yield net.respond(200, "{\"path\":\"" + path + "\"}");
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = 39474,
    workers = 1,
    routes = [
        "*" :: handle_any
    ]
}
"#;
        let (growth, drift) = serve_load_growth(
            "ram_serve_echo_nojit",
            ECHO,
            &["--no-jit"],
            39474,
            100000,
            "\"path\"",
        );
        assert!(
            growth <= 25,
            "interpreted echo handler grew {growth} MB across 100000 requests — \
             the phase-1 serve leak is back"
        );
        assert!(
            drift <= 3,
            "interpreted echo handler kept growing after the load stopped (+{drift} MB in 5 s)"
        );
    }

    /// The database FFI contract (phase-2 repair: the connection value must
    /// never alias a frame slot) plus the queryRaw/json path. A server doing
    /// queryRaw per request must answer all loads and hold memory.
    #[test]
    fn serve_queryraw_handler_memory_flat() {
        const ECHO_DB: &str = r#"
database: app {
    engine = "sqlite",
    path   = "phase0.db"
}

fiber handle_db(json: req -> json) {
    json: row = yield app.queryRaw("SELECT 1 AS id, 'probe' AS body").first();
    yield net.respond(200, row);
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = 39472,
    workers = 1,
    routes = [
        "*" :: handle_db
    ]
}
"#;
        let (growth, drift) =
            serve_load_growth("ram_serve_queryraw", ECHO_DB, &[], 39472, 40000, "probe");
        assert!(
            growth <= 20,
            "queryRaw handler grew {growth} MB across 40000 requests — the \
             db/json serve leak is back"
        );
        assert!(
            drift <= 3,
            "queryRaw handler kept growing after the load stopped (+{drift} MB in 5 s)"
        );
    }

    #[test]
    fn jit_call_ignoring_heap_arg_does_not_grow_memory() {
        let mut once_child = spawn_run("ram_arg_once", &sink_source(1));
        let peak_once = peak_private_mb_sampled(&mut once_child);
        let _ = once_child.wait();

        let mut many_child = spawn_run("ram_arg_many", &sink_source(40000));
        let peak_many = peak_private_mb_sampled(&mut many_child);
        let _ = many_child.wait();

        assert!(
            peak_once < 400 && peak_many < 400,
            "absolute sanity backstop blown: once={peak_once}MB many={peak_many}MB"
        );

        let limit = (peak_once as f64 * 1.8) as u64 + 60;
        assert!(
            peak_many <= limit,
            "40000 calls ignoring a fresh json argument peaked at {peak_many} MB, \
             over 1.8x + 60 MB of the single-call peak ({peak_once} MB) — the \
             unused-argument frame teardown leak is back"
        );
    }

    #[test]
    fn serve_handler_ignoring_req_does_not_grow_memory() {
        let (_file, mut server) =
            crate::common::spawn_program("ram_serve_ignore_req", SERVE_HANDLER);

        let connect_deadline = Instant::now() + Duration::from_secs(30);
        let conn = loop {
            match std::net::TcpStream::connect("127.0.0.1:39471") {
                Ok(c) => break c,
                Err(_) => {
                    if server.try_wait().expect("poll server").is_some() {
                        let _ = server.kill();
                        let _ = server.wait();
                        panic!("serve RAM guard: server exited before accepting");
                    }
                    if Instant::now() > connect_deadline {
                        let _ = server.kill();
                        let _ = server.wait();
                        panic!("serve RAM guard: server never accepted");
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };
        let mut writer = conn.try_clone().expect("clone stream");
        let mut reader = BufReader::new(conn);

        let one_request = |writer: &mut std::net::TcpStream,
                           reader: &mut BufReader<std::net::TcpStream>,
                           path: &str| {
            let req = format!(
                "GET {} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: keep-alive\r\n\r\n",
                path
            );
            writer.write_all(req.as_bytes()).expect("write request");
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("read response head");
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push_str(&line);
            }
            let mut body_len = 0usize;
            for line in head.lines() {
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    body_len = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; body_len];
            if body_len > 0 {
                reader.read_exact(&mut body).expect("read response body");
            }
            (head, body)
        };

        let settled = private_mb(&server);

        for i in 0..40000 {
            let (head, body) = one_request(&mut writer, &mut reader, &format!("/posts/{}", i % 97));
            let ok = head.starts_with("HTTP/1.1 200") && body == b"ok";
            assert!(
                ok,
                "request {} answered unexpectedly: {:?}",
                i,
                head.lines().next().unwrap_or("")
            );
        }

        std::thread::sleep(Duration::from_millis(5000));
        let after = private_mb(&server);
        std::thread::sleep(Duration::from_millis(5000));
        let after_settled = private_mb(&server);

        let _ = server.kill();
        let _ = server.wait();

        let growth = after.saturating_sub(settled);
        assert!(
            growth <= 20,
            "server grew {growth} MB across 40000 requests handled by a handler \
             that ignores its req parameter — the serve request-object leak is back"
        );
        let drift = after_settled.saturating_sub(after);
        assert!(
            drift <= 3,
            "server kept growing after the load stopped (+{drift} MB in 5 s) — \
             an active leak, not allocator settling"
        );
    }
}
