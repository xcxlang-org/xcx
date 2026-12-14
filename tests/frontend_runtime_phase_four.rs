#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use xcx::vm::utils::zip_folder;
use zip::ZipArchive;

#[test]
fn repl_rejects_input_without_changing_existing_or_new_bindings() {
    let mut input = String::from(
        "i: stable = 100;\n\
         i: syntax_retry = 1; i: = 2;\n\
         i: semantic_retry = 1; i: incompatible = \"text\";\n\
         i: compile_retry = 1; func dense_locals(-> i) { ",
    );
    for index in 0..257 {
        write!(input, "i: local_{index} = {index}; ").unwrap();
    }
    input.push_str(
        "return local_0; } >! dense_locals();\n\
         i: syntax_retry = 7; i: semantic_retry = 8; i: compile_retry = 9;\n\
         >! stable + syntax_retry + semantic_retry + compile_retry;\n\
         !exit\n",
    );

    let mut child = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg("--no-jit")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("[S119]"), "{stdout}");
    assert!(stdout.lines().any(|line| line == "124"), "{stdout}");
}

#[test]
fn script_arguments_are_identical_in_the_interpreter_and_jit() {
    let directory = ArtifactDirectory::new("phase_four_args");
    let script = directory.join("args.xcx");
    fs::write(
        &script,
        "func read_arg(i: offset -> s) { array:s: values = env.args(); return values[offset]; }\n\
         for i in 2 to 5 do\n>! read_arg(i);\nend\n",
    ).unwrap();

    for flags in [vec!["--no-jit"], vec!["--threshold=1", "--no-inline"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg(&script).args(&flags)
            .args(["--", "--version", "a|b", "", "--no-jit"])
            .output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert_eq!(stdout.lines().collect::<Vec<_>>(), ["--version", "a|b", "", "--no-jit"], "{flags:?}");
    }
    directory.complete();
}

#[test]
fn zip_preserves_same_named_inputs_and_omits_its_own_outputs() {
    let directory = ArtifactDirectory::new("phase_four_zip");
    let source = directory.join("tree");
    fs::create_dir_all(source.join("nested")).unwrap();
    fs::write(source.join("nested/bundle.zip"), b"nested archive").unwrap();
    fs::write(source.join("nested/bundle.zip.tmp"), b"nested temporary file").unwrap();
    fs::write(source.join("bundle.zip"), b"root archive").unwrap();
    fs::write(source.join("bundle.zip.tmp"), b"root temporary file").unwrap();
    fs::write(source.join(".pax_token"), b"private token fixture").unwrap();

    for (target, includes_root_archive) in [
        (directory.join("bundle.zip"), true),
        (source.join("./bundle.zip"), false),
    ] {
        zip_folder(source.to_str().unwrap(), target.to_str().unwrap()).unwrap();
        let mut zip = ZipArchive::new(fs::File::open(target).unwrap()).unwrap();
        let expected = [
            ("nested/bundle.zip", "nested archive"),
            ("nested/bundle.zip.tmp", "nested temporary file"),
            ("bundle.zip.tmp", "root temporary file"),
        ];
        for (name, contents) in expected {
            let mut actual = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut actual).unwrap();
            assert_eq!(actual, contents);
        }
        assert_eq!(zip.by_name("bundle.zip").is_ok(), includes_root_archive);
        assert!(zip.by_name(".pax_token").is_err());
        assert!(zip.file_names().all(|name| !name.starts_with(".zip-")));
    }
    assert_eq!(fs::read(source.join("bundle.zip.tmp")).unwrap(), b"root temporary file");
    directory.complete();
}

#[test]
fn dry_run_output_failure_reports_the_operation_and_error_kind() {
    let directory = ArtifactDirectory::new("phase_four_mail");
    fs::write(directory.join("mail_outbox"), b"mail outbox is a file").unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail/send_short_circuit.xcx");
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg("--no-jit").arg(source)
        .env("XCX_TEST_SEND_MAIL", "true")
        .current_dir(&directory).output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("R612: mail dry-run output failed during OpenOutbox (NotADirectory)"), "{stderr}");
    assert!(!stderr.contains("The right operand ran."));
    assert!(!stderr.contains(&*directory.to_string_lossy()));
    directory.complete();
}
