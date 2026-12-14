//! RAM guards for the JIT string-concat leak class: a user-defined function
//! that builds its return value with chained `+` concatenation allocates an
//! owned heap string per intermediate, so every overwritten intermediate must
//! be released exactly like the interpreter does. Guards assert private-memory
//! growth deltas — never wall-clock thresholds — so they hold on any hardware.

#[path = "common/mod.rs"]
pub mod common;

#[cfg(windows)]
mod windows_guard {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::Child;
    use std::time::{Duration, Instant};

    fn concat_source(iters: u32) -> String {
        let body = "Maybe walking weekend writing rarely those there feature commit load everything merge thinking after. Lucky and the cache measuring something building here walking! Small server weekend tomorrow request cache done everything. Maybe walking weekend writing rarely those there feature commit load everything merge thinking after. Lucky and the cache measuring something building here walking! Small server weekend tomorrow request cache done everything.";
        format!(
            r#"
s: c_body = "{body}";
s: c_author = "grumpy_quartz_9263";
s: c_created = "2025-01-01T00:43:29.561Z";

func json_escape(s: raw -> s) {{
    return raw.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n").replace("\r", "\\r").replace("\t", "\\t");
}}

func format_post(i: id, s: body, s: created_at, s: author, i: like_count -> s) {{
    return "{{\"id\":" + s(id) + ",\"body\":\"" + json_escape(body) + "\",\"created_at\":\"" + created_at + "\",\"author\":\"" + json_escape(author) + "\",\"like_count\":" + s(like_count) + "}}";
}}

i: k = 0;
i: total = 0;
s: out = "";
while (k < {iters}) do
    out = format_post(42, c_body, c_created, c_author, 5);
    total = total + out.length;
    k = k + 1;
end
>! s(total);
"#
        )
    }

    pub const SERVE_CONCAT: &str = r#"
s: c_body = "Maybe walking weekend writing rarely those there feature commit load everything merge thinking after. Lucky and the cache measuring something building here walking! Small server weekend tomorrow request cache done everything.";
s: c_author = "grumpy_quartz_9263";
s: c_created = "2025-01-01T00:43:29.561Z";

func json_escape(s: raw -> s) {
    return raw.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n").replace("\r", "\\r").replace("\t", "\\t");
}

func format_post(i: id, s: body, s: created_at, s: author, i: like_count -> s) {
    return "{\"id\":" + s(id) + ",\"body\":\"" + json_escape(body) + "\",\"created_at\":\"" + created_at + "\",\"author\":\"" + json_escape(author) + "\",\"like_count\":" + s(like_count) + "}";
}

fiber handle_any(json: req -> json) {
    s: posts_json = "{\"posts\":[";
    i: i = 0;
    while (i < 20) do
        if (i > 0) then
            posts_json = posts_json + ",";
        end
        posts_json = posts_json + format_post(42, c_body, c_created, c_author, 5);
        i = i + 1;
    end
    posts_json = posts_json + "]}";
    yield net.respond(200, posts_json);
    return <<< {} >>>;
}

serve: api {
    host = "127.0.0.1",
    port = 39475,
    workers = 1,
    routes = [
        "*" :: handle_any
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

    /// RAM guard programs run one at a time so memory measurements never
    /// share the machine with another guard's load.
    static GUARD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn serve_load_growth_warmup(
        name: &str,
        source: &str,
        port: u16,
        requests: usize,
        warmup: usize,
        body_must_contain: &str,
    ) -> (u64, u64) {
        let _guard = GUARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_file, mut server) = crate::common::spawn_program(name, source);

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

        let one_request = |writer: &mut std::net::TcpStream,
                               reader: &mut BufReader<std::net::TcpStream>,
                               i: usize| {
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
        };

        for i in 0..warmup {
            one_request(&mut writer, &mut reader, i);
        }

        let settled = private_mb(&server);

        for i in 0..requests {
            one_request(&mut writer, &mut reader, warmup + i);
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

    /// The concat class: a JIT-compiled function returning a chained-`+`
    /// string leaked every overwritten intermediate (the pointer analysis
    /// disarmed the destination release after every arith op). 80000 calls
    /// must stay within the single-call peak envelope.
    #[test]
    fn jit_concat_return_chain_memory_flat() {
        let _guard = GUARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let mut once_child = spawn_run("ram_concat_once", &concat_source(1));
        let peak_once = peak_private_mb_sampled(&mut once_child);
        let _ = once_child.wait();

        let mut many_child = spawn_run("ram_concat_many", &concat_source(80000));
        let peak_many = peak_private_mb_sampled(&mut many_child);
        let _ = many_child.wait();

        assert!(
            peak_once < 400 && peak_many < 400,
            "absolute sanity backstop blown: once={peak_once}MB many={peak_many}MB"
        );

        let limit = (peak_once as f64 * 1.8) as u64 + 60;
        assert!(
            peak_many <= limit,
            "80000 chained-concat calls peaked at {peak_many} MB, over 1.8x + 60 MB \
             of the single-call peak ({peak_once} MB) — the JIT string-concat \
             intermediate leak is back"
        );
    }

    /// The serve class: a handler building its response through a UDF with a
    /// chained-`+` return (plus the self-append accumulator) leaked tens of
    /// KB per request under load. 20000 requests must stay within the
    /// allocator's settling envelope.
    #[test]
    fn serve_concat_handler_memory_flat() {
        let (growth, drift) = serve_load_growth_warmup(
            "ram_serve_concat",
            SERVE_CONCAT,
            39475,
            20000,
            2000,
            "like_count",
        );
        assert!(
            growth <= 25,
            "concat handler grew {growth} MB across 20000 requests — the JIT \
             string-concat serve leak is back"
        );
        assert!(
            drift <= 3,
            "concat handler kept growing after the load stopped (+{drift} MB in 5 s)"
        );
    }
}
