use std::process::{Command, Output};

fn parse(input: &str, engine: &str) -> Output {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/runtime/json_parse_trailing_input.xcx"
    );
    Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args([engine, fixture, "--", input])
        .output()
        .expect("run JSON parsing fixture")
}

#[test]
fn json_parse_accepts_json_whitespace_after_strict_and_relaxed_values() {
    for engine in ["--threshold=1", "--no-jit"] {
        for input in ["[1] \t\r\n", "{1} \t\r\n"] {
            let output = parse(input, engine);
            assert_eq!(output.status.code(), Some(0), "{engine}: {input:?}: {output:?}");
            assert!(output.stderr.is_empty(), "{engine}: {input:?}: {output:?}");
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "[1]");
        }
    }
}

#[test]
fn json_parse_rejects_trailing_text_and_additional_values_with_r305() {
    for engine in ["--threshold=1", "--no-jit"] {
        for input in ["[1] trailing", "[1] [2]", "true false", "{1} trailing", "{1} {2}"] {
            let output = parse(input, engine);
            assert_eq!(output.status.code(), Some(1), "{engine}: {input:?}: {output:?}");
            assert!(output.stdout.is_empty(), "{engine}: {input:?}: {output:?}");
            let diagnostic = String::from_utf8_lossy(&output.stderr);
            assert!(diagnostic.contains("Invalid JSON (R305):"), "{engine}: {input:?}: {diagnostic}");
        }
    }
}
