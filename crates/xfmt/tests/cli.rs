#![allow(clippy::unwrap_used)]

use std::{fs, process::Command};

use tempfile::TempDir;

fn xfmt(files: &[(&str, &str)], arguments: &[&str]) -> (TempDir, String, i32) {
    let directory = TempDir::new().unwrap();
    for (name, contents) in files {
        fs::write(directory.path().join(name), contents).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(arguments)
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    (directory, stdout, output.status.code().unwrap())
}

fn rules(stdout: &str) -> Vec<&str> {
    stdout
        .lines()
        .filter_map(|line| line.split(' ').nth(1))
        .collect()
}

#[test]
fn clean_files_print_nothing_and_exit_zero() {
    let (_, stdout, code) = xfmt(&[("a.py", "x = 1\n"), ("b.rs", "fn main() {}\n")], &["."]);
    assert_eq!((stdout.as_str(), code), ("", 0));
}

#[test]
fn one_run_formats_and_reports_comments_across_languages() {
    let files = [
        ("a.py", "x = 1   \n# why"),
        ("b.ts", "let x = 1; // why\n"),
        ("c.yaml", "a: 1 # why\n"),
    ];
    let (directory, stdout, code) = xfmt(&files, &["."]);
    assert_eq!(
        fs::read_to_string(directory.path().join("a.py")).unwrap(),
        "x = 1\n# why\n"
    );
    assert_eq!(rules(&stdout), ["comment:", "comment:", "comment:"]);
    assert!(
        stdout.starts_with("./a.py:2:1 comment: Delete this comment."),
        "{stdout}"
    );
    assert_eq!(code, 1);
}

#[test]
fn check_reports_unformatted_files_without_writing() {
    let (directory, stdout, code) = xfmt(&[("a.py", "x = 1  \n")], &["--check", "."]);
    assert_eq!(
        fs::read_to_string(directory.path().join("a.py")).unwrap(),
        "x = 1  \n"
    );
    assert_eq!((rules(&stdout), code), (vec!["format:"], 1));
}

#[test]
fn whitespace_inside_strings_is_kept() {
    let source = "x = \"\"\"a  \nb\t\n\"\"\"\n";
    let (directory, _, code) = xfmt(&[("a.py", source)], &["."]);
    assert_eq!(
        fs::read_to_string(directory.path().join("a.py")).unwrap(),
        source
    );
    assert_eq!(code, 0);
}

#[test]
fn licenses_shebangs_docs_and_issue_links_are_kept() {
    let files = [
        (
            "a.py",
            "#!/usr/bin/env python3\n# Copyright 2026 Harville Labs\nx = 1\n",
        ),
        ("b.rs", "/// Adds one.\npub fn f() {}\n"),
        ("c.ts", "// https://github.com/a/b/issues/1\nlet x = 1;\n"),
        ("d.py", "# /// script\n# dependencies = []\n# ///\nx = 1\n"),
    ];
    let (_, stdout, code) = xfmt(&files, &["."]);
    assert_eq!((stdout.as_str(), code), ("", 0));
}

#[test]
fn suppressions_and_long_files_are_reported() {
    let long = "x = 1\n".repeat(501);
    let files = [("a.py", "import os  # noqa\n"), ("b.py", long.as_str())];
    let (_, stdout, code) = xfmt(&files, &["."]);
    assert_eq!(
        (rules(&stdout), code),
        (vec!["suppression:", "file-length:"], 1)
    );
}

#[test]
fn strings_nested_in_an_interpolation_are_linted_without_crashing() {
    let source = "x = f\"\"\"{d['a']}  \n{\n    y  # why\n}\"\"\"\n";
    let (directory, stdout, _) = xfmt(&[("a.py", source)], &["."]);
    assert_eq!(
        fs::read_to_string(directory.path().join("a.py")).unwrap(),
        source
    );
    assert_eq!(rules(&stdout), ["comment:"]);
}
