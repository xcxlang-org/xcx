use std::path::Path;
use std::process::Command;

#[test]
fn each_pax_frame_clears_the_viewport_before_drawing() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg(workspace.join("tests/fixtures/runtime/pax_terminal_frames.xcx"))
        .current_dir(workspace)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let frames = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        frames,
        concat!(
            "\x1b[2J\x1b[HPAX package manager\r\nInstalled packages\r\nSearch registry\r\n\r\nEnter to select",
            "\x1b[2J\x1b[HNo packages installed\r\n\r\nEsc to go back"
        )
    );
}
