//! Regression (B2): `json.parse` in a loop must release the previous
//! iteration's parse result when the destination register is overwritten.
//!
//! Two probes over the same program:
//! 1. the process runs under the memory watchdog with a low
//!    `XCX_MAX_RAM_MB` ceiling — the pre-fix JIT grew ~48 MB per parse of
//!    the same payload and hits the ceiling hard, the fixed JIT exits
//!    cleanly;
//! 2. with `XCX_WATCHDOG_DEBUG` the watchdog logs its private-bytes polls;
//!    the peak must stay near the payload-plus-one-tree footprint, which
//!    turns the fix into a numeric assertion instead of a crash/no-crash
//!    observation.

use std::process::Command;

const ITERATIONS: u32 = 2000;

fn loop_source() -> String {
    format!(
        "s: big = \"aaaaaaaaaaaaaaaa\";\n\
         i: k = 0;\n\
         while (k < 16) do\n\
         \x20   big = big + big;\n\
         \x20   k = k + 1;\n\
         end\n\
         s: payload = \"{{\\\"s\\\":\\\"\" + big + \"\\\",\\\"n\\\":42}}\";\n\
         json: parsed = <<<{{}}>>>;\n\
         i: n = 0;\n\
         while (n < {ITERATIONS}) do\n\
         \x20   parsed = json.parse(payload);\n\
         \x20   if (parsed.get(\"n\").toStr() != \"42\") then\n\
         \x20       halt.error >! \"iteration \" + n + \": value wrong\";\n\
         \x20   end\n\
         \x20   n = n + 1;\n\
         end\n\
         >! \"LOOP-OK\";\n"
    )
}

fn run_with_env(name: &str, envs: &[(&str, &str)]) -> (i32, String, String) {
    let dir = std::env::temp_dir().join("xcx_json_parse_loop_ram");
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join(format!("{name}.xcx"));
    std::fs::write(&file, loop_source()).expect("write temp xcx source");

    let exe = env!("CARGO_BIN_EXE_xcx");
    let mut cmd = Command::new(exe);
    cmd.arg(&file);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("failed to run xcx binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn json_parse_loop_survives_low_ram_ceiling() {
    let (code, stdout, stderr) = run_with_env("json_loop_ram_ceiling", &[("XCX_MAX_RAM_MB", "200")]);
    assert_eq!(
        code, 0,
        "json.parse loop must stay inside a 200 MB private-memory ceiling \
         (a per-iteration leak of the parse tree breaches it within ~200 \
         iterations); stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("LOOP-OK"),
        "loop must complete with correct values; stdout:\n{stdout}"
    );
}

#[test]
fn json_parse_loop_peak_private_memory_stays_flat() {
    let (_, _stdout, stderr) =
        run_with_env("json_loop_ram_peak", &[("XCX_WATCHDOG_DEBUG", "1")]);

    let mut peak_mb: usize = 0;
    for line in stderr.lines() {
        if let Some(rest) = line.strip_prefix("[watchdog] used=") {
            let mb_str: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(mb) = mb_str.parse::<usize>() {
                if mb > peak_mb {
                    peak_mb = mb;
                }
            }
        }
    }
    assert!(
        peak_mb > 0,
        "watchdog debug polls missing from stderr:\n{stderr}"
    );
    assert!(
        peak_mb < 120,
        "peak private memory {peak_mb} MB for {ITERATIONS} parses of a 1 MB \
         payload — flat ownership keeps this near payload+tree (~tens of MB); \
         a per-parse leak grows it by ~tree size per iteration"
    );
}
