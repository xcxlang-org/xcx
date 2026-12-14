#[path = "common/mod.rs"]
pub mod common;

#[cfg(target_arch = "x86_64")]
#[test]
fn loop_codegen_is_repeatable_across_processes() {
    let file = common::write_source("repeatable_loop_codegen", r#"
i: state = 1;
i: checksum = 0;
for n in 1 to 64 do
    state = (state * 1103515245 + 12345) % 2147483648;
    checksum = (checksum + state) % 2147483648;
end
>! state;
>! checksum;
"#);
    let mut expected = None;
    for _ in 0..12 {
        let output = std::process::Command::new(common::EXE)
            .args(["--no-inline", "--threshold=1"])
            .arg(&file)
            .env("XCX_JIT_DUMP_VCODE", "1")
            .output()
            .expect("run code generation probe");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 code generation output");
        assert!(output.status.success(), "{stderr}");
        let mut code = Vec::new();
        let mut in_code = false;
        for line in stderr.lines() {
            if line.starts_with("===== VCODE BEGIN ") {
                in_code = true;
                continue;
            }
            if line.starts_with("===== VCODE END ") {
                in_code = false;
                continue;
            }
            if !in_code {
                continue;
            }
            if line.contains("movabsq $0x") {
                let (_, destination) = line.split_once(',').expect("absolute move operands");
                code.push(format!("movabsq ADDRESS,{destination}"));
            } else {
                code.push(line.to_string());
            }
        }
        assert!(!code.is_empty(), "missing generated code: {stderr}");
        if let Some(expected) = &expected {
            assert_eq!(&code, expected);
        } else {
            expected = Some(code);
        }
    }
}
