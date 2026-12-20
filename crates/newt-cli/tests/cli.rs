//! Runs the built `newt` binary and checks its output.

use assert_cmd::Command;

#[test]
fn version_flag_prints_the_core_version() {
    let output = Command::cargo_bin("newt")
        .expect("the newt binary is built")
        .arg("--version")
        .output()
        .expect("newt runs");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("output is UTF-8");
    assert_eq!(stdout.trim(), format!("newt {}", newt_core::version()));
}
