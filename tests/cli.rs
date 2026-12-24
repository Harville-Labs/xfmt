#![allow(clippy::unwrap_used)]

use std::{
    fs,
    process::{Command, Output},
};

use tempfile::TempDir;

fn run(files: &[(&str, &str)], arguments: &[&str]) -> (TempDir, Output) {
    let directory = TempDir::new().unwrap();
    for (name, contents) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(arguments)
        .current_dir(directory.path())
        .output()
        .unwrap();
    (directory, output)
}

fn xfmt(files: &[(&str, &str)], arguments: &[&str]) -> (TempDir, String, i32) {
    let (directory, output) = run(files, arguments);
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
        ("b.ts", "const x = 1; // why\n"),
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
        ("c.ts", "// https://github.com/a/b/issues/1\nconst x = 1;\n"),
        ("d.py", "# /// script\n# dependencies = []\n# ///\nx = 1\n"),
    ];
    let (_, stdout, code) = xfmt(&files, &["."]);
    assert_eq!((stdout.as_str(), code), ("", 0));
}

#[test]
fn suppressions_and_long_files_are_reported() {
    let long = "x = 1\n".repeat(501);
    let files = [
        ("a.py", "import os  # noqa\n\nos.getcwd()\n"),
        ("b.py", long.as_str()),
    ];
    let (_, stdout, code) = xfmt(&files, &["."]);
    assert_eq!(
        (rules(&stdout), code),
        (vec!["suppression:", "file-length:"], 1)
    );
}

#[test]
fn strings_nested_in_an_interpolation_are_linted_without_crashing() {
    let source = "d = y = {}\nx = f\"\"\"{d['a']}  \n{\n    y  # why\n}\"\"\"\n";
    let (directory, stdout, _) = xfmt(&[("a.py", source)], &["."]);
    assert_eq!(
        fs::read_to_string(directory.path().join("a.py")).unwrap(),
        source
    );
    assert_eq!(rules(&stdout), ["format:", "comment:"]);
}

#[test]
fn agent_shortcuts_are_reported_in_every_language() {
    let cases = [
        (
            "a.py",
            "try:\n    print()\nexcept Exception:\n    pass\n",
            "swallowed-error:",
        ),
        (
            "a.py",
            "try:\n    print()\nexcept:\n    print()\n",
            "broad-catch:",
        ),
        (
            "a.py",
            "import os\n\nx = os.environ[\"A\"]\n",
            "scattered-environment:",
        ),
        (
            "a.py",
            "import pytest\n\n\n@pytest.mark.skip\ndef test_a(): ...\n",
            "skipped-test:",
        ),
        ("a.ts", "try { f(); } catch (e) {}\n", "swallowed-error:"),
        ("a.ts", "f(y as any);\n", "untyped-escape:"),
        ("a.ts", "it.skip(\"a\", f);\n", "skipped-test:"),
        ("a.ts", "it.only(\"a\", f);\n", "skipped-test:"),
        (
            "a.ts",
            "throw new Error(\"Not implemented\");\n",
            "placeholder:",
        ),
        ("a.ts", "console.log(x);\n", "debug:"),
        ("a.rs", "fn f() { todo!() }\n", "placeholder:"),
        (
            "a.go",
            "package a\n\nvar x = os.Getenv(\"A\")\n",
            "scattered-environment:",
        ),
        ("a.java", "<<<<<<< HEAD\n", "merge-conflict:"),
    ];
    for (name, source, rule) in cases {
        let (_, stdout, code) = xfmt(&[(name, source)], &["."]);
        assert_eq!((rules(&stdout), code), (vec![rule], 1), "{source}");
    }
}

#[test]
fn similar_looking_code_is_not_reported() {
    let files = [
        (
            "a.py",
            "match = 1\nx = \"breakpoint()\"\ntry:\n    print()\nexcept KeyError:\n    y = 1\n",
        ),
        ("config.py", "import os\n\nx = os.environ[\"A\"]\n"),
        (
            "a.ts",
            "const anyone = { log: 1 };\ntry { f(anyone); } catch (e) { g(e); }\n",
        ),
        ("b.ts", "test.skip(!ready, \"needs a server\");\n"),
        (
            "b.py",
            "try:\n    print()\nexcept TimeoutError:\n    pass\n",
        ),
        ("scripts/c.ts", "console.log(process.env.HOME);\n"),
        (
            "a.go",
            "// Package a does it.\npackage a\n\n// Run runs.\n// Twice.\nfunc (t *T) Run() {}\n",
        ),
        ("a.rs", "fn f(todo: bool) -> bool { !todo }\n"),
    ];
    let (_, stdout, code) = xfmt(&files, &["."]);
    assert_eq!((stdout.as_str(), code), ("", 0));
}

#[test]
fn control_flow_nested_past_four_levels_is_reported_once() {
    let python = "def f(a, c, d, e, g, h):\n    if a:\n        for _ in c:\n            while d:\n                with e:\n                    if g:\n                        h()\n";
    let rust =
        "fn f() { if a { for b in c { while d { loop { if g { h() } else { i() } } } } } }\n";
    let flat = "f({ a: { b: { c: { d: { e: { f: 1 } } } } } });\n";
    let chain = "if (a) { b(); } else if (c) { d(); } else if (e) { f(); } else if (g) { h(); } else if (i) { j(); }\n";
    let files = [
        ("a.py", python),
        ("b.rs", rust),
        ("c.ts", flat),
        ("d.ts", chain),
    ];
    let (_, stdout, _) = xfmt(&files, &["."]);
    assert_eq!(rules(&stdout), ["nesting:", "nesting:"], "{stdout}");
    assert!(stdout.starts_with("./a.py:6:21 "), "{stdout}");
}

#[test]
fn migrations_and_generated_files_are_never_touched() {
    let migration = "-- why  \nselect 1;  ";
    let generated = "// Code generated by protoc. DO NOT EDIT.\n\nvar x = 1  \n";
    let files = [("db/migrations/1.sql", migration), ("a.pb.go", generated)];
    for arguments in [&["."][..], &["db/migrations/1.sql", "a.pb.go"]] {
        let (directory, stdout, code) = xfmt(&files, arguments);
        assert_eq!((stdout.as_str(), code), ("", 0), "{arguments:?}");
        for (name, source) in files {
            let after = fs::read_to_string(directory.path().join(name)).unwrap();
            assert_eq!(after, source, "{arguments:?}");
        }
    }
}

const EXCEPTIONS: &str = "exclude = [\"gen/\"]\n\n[[allow]]\nrule = \"comment\"\npaths = [\"docs/**\"]\nreason = \"Examples explain themselves.\"\n";

#[test]
fn the_config_file_excludes_paths_and_allows_one_rule_in_one_place() {
    let files = [
        ("xfmt.toml", EXCEPTIONS),
        ("gen/a.py", "x = 1   \n# why\n"),
        ("docs/a.py", "# why\nx = 1  # noqa\n"),
        ("src/a.py", "# why\nx = 1\n"),
    ];
    for arguments in [&["."][..], &["gen", "docs", "src"]] {
        let (_, stdout, code) = xfmt(&files, arguments);
        assert_eq!(
            (rules(&stdout), code),
            (vec!["suppression:", "comment:"], 1),
            "{arguments:?}"
        );
    }
    let (_, stdout, code) = xfmt(&files, &["gen/a.py"]);
    assert_eq!((stdout.as_str(), code), ("", 0));
}

#[test]
fn a_config_mistake_stops_the_run_before_any_file_changes() {
    let cases = [
        ("exclud = []\n", "unknown field `exclud`"),
        (
            "[[allow]]\nrule = \"coment\"\npaths = [\"a\"]\nreason = \"b\"\n",
            "no rule called `coment`",
        ),
        (
            "[[allow]]\nrule = \"comment\"\npaths = [\"a\"]\n",
            "missing field `reason`",
        ),
        (
            "[[allow]]\nrule = \"comment\"\npaths = [\"a\"]\nreason = \" \"\n",
            "needs a reason",
        ),
        (
            "[[allow]]\nrule = \"comment\"\npaths = []\nreason = \"b\"\n",
            "needs at least one path",
        ),
        ("exclude = [\"a{\"]\n", "a{"),
        (
            "indent-width = 0\n",
            "`indent-width` has to be a number from 1 to 8.",
        ),
        (
            "indent-width = 9\n",
            "`indent-width` has to be a number from 1 to 8.",
        ),
        ("indent-width = \"tab\"\n", "expected i64"),
        (
            "line-width = 39\n",
            "`line-width` has to be a number from 40 to 320.",
        ),
        (
            "line-width = -1\n",
            "`line-width` has to be a number from 40 to 320.",
        ),
    ];
    for (config, expected) in cases {
        let (directory, output) = run(&[("xfmt.toml", config), ("a.py", "x = 1  \n")], &["."]);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(expected), "{expected}: {stderr}");
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(
            fs::read_to_string(directory.path().join("a.py")).unwrap(),
            "x = 1  \n"
        );
    }
}

#[test]
fn scripts_in_a_component_are_formatted_and_linted_in_place() {
    let source = "<p  >a</p>\n<script lang=\"ts\">\nexport let a:any=1\n</script>\n";
    let formatted = "<p>a</p>\n\n<script lang=\"ts\">\nexport let a: any = 1;\n</script>\n";
    let (directory, stdout, code) = xfmt(&[("a.svelte", source)], &["."]);
    assert!(
        stdout.starts_with("./a.svelte:4:13 untyped-escape:"),
        "{stdout}"
    );
    assert_eq!(code, 1);
    let written = fs::read_to_string(directory.path().join("a.svelte")).unwrap();
    assert_eq!(written, formatted);
}

const UNSAFE: &str = "fn f(p: *const u8) -> u8 {
    // SAFETY: The caller checked `p`,
    // and nothing else writes to it.
    let value =
        unsafe { *p };
    // SAFETY: Nothing here is unsafe.
    let unsafe_name = value;
    // Adds one.
    unsafe_name + 1
}
";

#[test]
fn safety_comments_stay_above_unsafe_code_with_the_flag_or_the_setting() {
    let lines = |files: &[(&str, &str)], arguments: &[&str]| -> Vec<String> {
        let (_, stdout, _) = xfmt(files, arguments);
        let places = stdout.lines().filter(|line| line.contains(" comment: "));
        places
            .map(|line| line.split(':').nth(1).unwrap().to_owned())
            .collect()
    };
    let code = ("a.rs", UNSAFE);
    assert_eq!(lines(&[code], &["."]), ["2", "3", "5", "7"]);
    assert_eq!(lines(&[code], &["--safety-comments", "."]), ["5", "7"]);
    let setting = ("xfmt.toml", "safety-comments = true\n");
    assert_eq!(lines(&[code, setting], &["."]), ["5", "7"]);
}

#[cfg(unix)]
#[test]
fn scripts_without_an_extension_are_found_by_their_first_line() {
    use std::os::unix::fs::PermissionsExt;

    let files = [
        ("run", "#!/usr/bin/env bash\nif a; then\n    b\nfi\n"),
        ("LICENSE", "a   b\n"),
        ("tool", "#!/usr/bin/env python3\nx = (  1)\n"),
        ("a.zsh", "if a; then\n    b\nfi\n"),
        ("chart.sh.tpl", "a   b\n"),
    ];
    let (directory, _) = run(&files, &["missing"]);
    let script = directory.path().join("run");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg(".")
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    let formatted = "#!/usr/bin/env bash\nif a; then\n  b\nfi\n";
    assert_eq!(fs::read_to_string(&script).unwrap(), formatted);
    let mode = fs::metadata(&script).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
    for (name, contents) in &files[1..] {
        let kept = fs::read_to_string(directory.path().join(name)).unwrap();
        assert_eq!(kept, *contents, "{name}");
    }
}

#[test]
fn limits_come_from_the_config_file() {
    let nested = "def f(a):\n    if a:\n        for b in a:\n            print(b)\n";
    let lines = "x = 1\n".repeat(20);
    let code = "fn f() {\n    if a {\n        while b {\n            g();\n        }\n    }\n}\n";
    let files = [("a.py", nested), ("b.py", &lines), ("c.rs", code)];
    assert_eq!(xfmt(&files, &["."]).2, 0);
    let limits = ("xfmt.toml", "[limits]\nfile-lines = 10\nnesting = 1\n");
    let (_, stdout, _) = xfmt(&[&files[..], &[limits]].concat(), &["."]);
    assert_eq!(
        rules(&stdout),
        ["nesting:", "file-length:", "nesting:"],
        "{stdout}"
    );
    assert!(stdout.contains("over the limit of 10"), "{stdout}");
    let limits = (
        "xfmt.toml",
        "[limits]\nfunction-lines = 2\nparameters = 1\n",
    );
    let files = [("a.py", nested), ("b.rs", "fn f(a: A, b: B) {}\n"), limits];
    let (_, stdout, _) = xfmt(&files, &["."]);
    let found = ["function-length:", "parameter-count:"];
    assert_eq!(rules(&stdout), found, "{stdout}");
}

#[test]
fn the_licenses_include_the_notices_that_gofmt_and_swift_format_require() {
    let (_, stdout, code) = xfmt(&[], &["--licenses"]);
    assert_eq!(code, 0);
    assert!(stdout.contains("MIT License"), "{stdout}");
    assert!(stdout.contains("The Go Authors"), "{stdout}");
    assert!(stdout.contains("Runtime Library Exception"), "{stdout}");
}
