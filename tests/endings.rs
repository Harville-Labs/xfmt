#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{fs, path::Path, process::Command};

use tempfile::TempDir;

fn project(files: &[(&str, &str)]) -> TempDir {
    let folder = TempDir::new().unwrap();
    fs::create_dir(folder.path().join(".git")).unwrap();
    for (name, text) in files {
        fs::write(folder.path().join(name), text).unwrap();
    }
    folder
}

fn xfmt(folder: &Path, arguments: &[&str]) -> (String, i32) {
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    (stdout, output.status.code().unwrap())
}

fn read(folder: &TempDir, name: &str) -> String {
    fs::read_to_string(folder.path().join(name)).unwrap()
}

#[test]
fn every_file_gets_the_ending_that_most_files_have() {
    let unix = project(&[
        ("a.py", "x = 1\n"),
        ("b.ts", "f();\n"),
        ("c.py", "x  = 1\r\ny = 2\r\n"),
    ]);
    assert_eq!(xfmt(unix.path(), &["."]).1, 0);
    assert_eq!(read(&unix, "c.py"), "x = 1\ny = 2\n");

    let windows = project(&[
        ("a.py", "x = 1\r\n"),
        ("b.ts", "f();\r\n"),
        ("f.rs", "fn f() {}\r\n"),
        ("g.toml", "a = 1\r\n"),
        ("c.py", "x  = 1\ny = 2\n"),
        ("d.svelte", "<script>\nf()\n</script>\n<p>a</p>\n"),
        ("e.lua", "f()\n"),
    ]);
    assert_eq!(xfmt(windows.path(), &["."]).1, 0);
    assert_eq!(read(&windows, "a.py"), "x = 1\r\n");
    assert_eq!(read(&windows, "c.py"), "x = 1\r\ny = 2\r\n");
    let component = "<script>\r\nf();\r\n</script>\r\n\r\n<p>a</p>\r\n";
    assert_eq!(read(&windows, "d.svelte"), component);
    assert_eq!(read(&windows, "e.lua"), "f()\r\n");
    assert_eq!(xfmt(windows.path(), &["--check", "."]), (String::new(), 0));
}

#[test]
fn a_run_on_one_file_follows_the_rest_of_the_project() {
    let folder = project(&[
        ("a.py", "x = 1\r\n"),
        ("b.py", "y = 1\r\n"),
        ("c.py", "z = 1\n"),
    ]);
    let (stdout, code) = xfmt(folder.path(), &["--check", "c.py"]);
    let expected =
        "c.py:1:1 format: The lines have to end with CRLF. Run `xfmt` and commit the result.\n";
    assert_eq!((stdout.as_str(), code), (expected, 1));
    assert_eq!(xfmt(folder.path(), &["c.py"]).1, 0);
    assert_eq!(read(&folder, "c.py"), "z = 1\r\n");
}

#[test]
fn the_setting_beats_the_majority() {
    let folder = project(&[
        ("xfmt.toml", "line-endings = \"crlf\"\n"),
        ("a.py", "x = 1\n"),
        ("b.py", "y = 1\n"),
        ("c.sh", "echo a\r\n"),
    ]);
    assert_eq!(xfmt(folder.path(), &["."]).1, 0);
    assert_eq!(read(&folder, "a.py"), "x = 1\r\n");
    assert_eq!(read(&folder, "xfmt.toml"), "line-endings = \"crlf\"\r\n");
    assert_eq!(read(&folder, "c.sh"), "echo a\n");
}

#[test]
fn endings_inside_a_string_stay_where_they_reach_the_program() {
    let sql = "INSERT INTO t VALUES ('a\r\nb');\r\n";
    let folder = project(&[("a.py", "x = 1\n"), ("b.py", "y = 1\n"), ("c.sql", sql)]);
    assert_eq!(xfmt(folder.path(), &["."]).1, 0);
    assert_eq!(read(&folder, "c.sql"), sql);
}

#[test]
fn findings_point_to_the_same_place_with_either_ending() {
    let unix = "x = 1\n\n\ndef f(a=[]):\n    return a\n";
    let first = project(&[("a.py", unix)]);
    let second = project(&[("a.py", &unix.replace('\n', "\r\n"))]);
    let expected = xfmt(first.path(), &["."]);
    assert!(expected.0.starts_with("./a.py:4:"), "{}", expected.0);
    assert_eq!(xfmt(second.path(), &["."]), expected);
    assert_eq!(xfmt(second.path(), &["--check", "."]), expected);
}
