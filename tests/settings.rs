#![allow(clippy::unwrap_used)]

use std::{fs, process::Command};

use tempfile::TempDir;

const PYTHON: &str = "def f(alpha, beta):\n    return max(alpha, beta, alpha, beta, 1)\n";
const SCRIPT: &str = "function f(a) {\n  return gather(alpha, beta, gamma);\n}\n";

#[test]
fn a_run_lays_out_every_file_by_the_settings_of_the_project() {
    let directory = TempDir::new().unwrap();
    let path = |name: &str| directory.path().join(name);
    let run = |arguments: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
            .args(arguments)
            .current_dir(directory.path())
            .output()
            .unwrap();
        output.status.code()
    };
    fs::write(path("a.py"), PYTHON).unwrap();
    fs::write(path("a.ts"), SCRIPT).unwrap();
    assert_eq!(run(&["--check", "."]), Some(0));

    fs::write(path("xfmt.toml"), "indent-width = 3\nline-width = 40\n").unwrap();
    assert_eq!(run(&["--check", "."]), Some(1));
    assert_eq!(run(&["."]), Some(0));
    let python = "def f(alpha, beta):\n   return max(\n      alpha, beta, alpha, beta, 1\n   )\n";
    assert_eq!(fs::read_to_string(path("a.py")).unwrap(), python);
    let script = "function f(a) {\n   return gather(alpha, beta, gamma);\n}\n";
    assert_eq!(fs::read_to_string(path("a.ts")).unwrap(), script);
    assert_eq!(run(&["--check", "."]), Some(0));
}
