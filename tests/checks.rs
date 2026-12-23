#![allow(clippy::unwrap_used)]

mod support;

use std::{fs, path::Path, process::Command};

use support::folder;

const NO_PRINT: &str = r#"
[[check]]
name = "no-print"
message = "Use the logger."
paths = ["src/**/*.py", "!tests/"]
forbid = "print(...)"
bad = "print(user)"
good = "log.info(user)"
"#;

const NUMBERED: &str = r#"
[[check]]
name = "numbered"
message = "Number it."
paths = ["/migrations/"]
run = ["sh", "check.sh"]
"#;

const EVERYWHERE: &str = r#"
[[check]]
name = "always"
message = "Fix it."
run = ["sh", "check.sh"]
"#;

/// Runs xfmt in a folder, and returns its exit code, its findings, and its errors.
fn run(folder: &Path, arguments: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        output.status.code(),
        text(output.stdout),
        text(output.stderr),
    )
}

fn with<'a>(settings: &'a str, others: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    [&[(".git/HEAD", ""), ("xfmt.toml", settings)], others].concat()
}

#[test]
fn a_finding_of_a_check_prints_like_any_other_and_can_be_allowed() {
    let allow =
        "\n[[allow]]\nrule = \"no-print\"\npaths = [\"/src/cli.py\"]\nreason = \"It prints.\"\n";
    let settings = [NO_PRINT, allow].concat();
    let folder = folder(&with(
        &settings,
        &[
            ("src/a.py", "x = 'print(1)'\ny = [print(x)]\nbreakpoint()\n"),
            ("src/cli.py", "print(1)\n"),
            ("src/deep/tests/a.py", "print(1)\n"),
            ("other/a.py", "print(1)\n"),
        ],
    ));
    let (code, findings, _) = run(
        folder.path(),
        &["src/a.py", "src/cli.py", "src/deep", "other"],
    );
    assert_eq!(code, Some(1));
    let mut lines = findings.lines();
    assert_eq!(lines.next(), Some("src/a.py:2:6 no-print: Use the logger."));
    assert!(lines.next().unwrap().starts_with("src/a.py:3:1 debug: "));
    assert_eq!(lines.next(), None);
}

#[test]
fn checks_hold_where_formatting_is_off_but_not_in_excluded_files() {
    let start =
        "exclude = [\"/src/old/\"]\n\n[[override]]\npaths = [\"/src/web/\"]\nformat = false\n";
    let settings = [start, NO_PRINT].concat();
    let files = [
        ("src/old/a.py", "print(1)\n"),
        ("src/web/a.py", "print( 1 )\r\n"),
    ];
    let folder = folder(&with(&settings, &files));
    let (_, findings, _) = run(folder.path(), &["--check", "src"]);
    assert_eq!(findings, "src/web/a.py:1:1 no-print: Use the logger.\n");
}

#[test]
fn a_mistake_in_a_check_stops_the_run_and_says_what_to_change() {
    for (from, to, problem) in [
        (
            "print(user)",
            "show(user)",
            "doesn't report its `bad` example in Python: `show(user)`",
        ),
        (
            "log.info(user)",
            "print(1)",
            "reports its `good` example in Python: `print(1)`",
        ),
        ("bad = \"print(user)\"\n", "", "needs `bad` and `good`"),
        (
            "\"print(...)\"",
            "[\"print(...)\", \"os.environ\"]",
            "has `os.environ` in it",
        ),
        (
            "\"print(...)\"",
            "\"print(\"",
            "`print(` has a bracket without its partner",
        ),
        ("\"print(...)\"", "[]", "forbids nothing"),
        (
            "src/**/*.py",
            "/src/",
            "`/src/` doesn't say which language to read",
        ),
        ("\"src/**/*.py\", ", "", "needs a path to look at"),
        ("no-print", "No_Print", "lower case"),
        ("no-print", "comment", "is the name of a rule in xfmt"),
        ("Use the logger.", " ", "Say in `message`"),
        ("forbid =", "forbids =", "unknown field `forbids`"),
        ("forbid =", "run = \"a\"\nforbid =", "needs one of `forbid`"),
        (
            "forbid = \"print(...)\"",
            "run = \"a.sh\"",
            "Test the script itself",
        ),
        ("forbid =", "forbid-import =", "isn't a module"),
    ] {
        let settings = NO_PRINT.replace(from, to);
        let folder = folder(&with(&settings, &[("src/a.py", "x  = 1\n")]));
        let (code, _, errors) = run(folder.path(), &["."]);
        assert_eq!(code, Some(2), "{to}: {errors}");
        assert!(errors.contains(problem), "{problem}: {errors}");
        let text = fs::read_to_string(folder.path().join("src/a.py")).unwrap();
        assert_eq!(text, "x  = 1\n");
    }
    let twice = [NO_PRINT, NO_PRINT].concat();
    let words = NUMBERED.replace("[\"sh\", \"check.sh\"]", "\"sh check.sh\"");
    for (settings, problem) in [
        (twice, "is the name of two checks"),
        (words, "Write its words as a list: [\"sh\", \"check.sh\"]"),
    ] {
        let folder = folder(&with(&settings, &[]));
        let (code, _, errors) = run(folder.path(), &["."]);
        assert!(code == Some(2) && errors.contains(problem), "{errors}");
    }
}

#[test]
fn a_check_without_files_is_reported_by_a_run_on_everything() {
    let folder = folder(&with(NO_PRINT, &[("a.py", "x = 1\n")]));
    let (code, findings, _) = run(folder.path(), &["."]);
    let expected = "./xfmt.toml:3:8 stale-setting: The paths of `no-print` match no file that \
                    xfmt reads. Correct them, or delete the check.\n";
    assert_eq!((code, &*findings), (Some(1), expected));
    assert_eq!(run(folder.path(), &["a.py"]).0, Some(0));

    let script = NUMBERED.replace("[\"sh\", \"check.sh\"]", "\"true\"");
    let folder = self::folder(&with(&script, &[("a.py", "x = 1\n")]));
    let (code, findings, _) = run(folder.path(), &["."]);
    assert!(code == Some(1) && findings.contains("`numbered` match no file. "));
}

#[test]
fn lines_of_a_script_that_name_a_place_become_findings() {
    let script = "echo './migrations/b.sql:2:3: No number.'\necho 'migrations/a.sql:1'\n\
                  echo 'missing.sql:1:1 no'\necho '2 problems' >&2\nexit 1\n";
    let sql = "SELECT 1;\nSELECT 2;\n";
    let files = [
        ("check.sh", script),
        ("migrations/a.sql", sql),
        ("migrations/b.sql", sql),
    ];
    let folder = folder(&with(NUMBERED, &files));
    let expected = "./migrations/a.sql:1:1 numbered: Number it.\n\
                    ./migrations/b.sql:2:3 numbered: Number it. No number.\n";
    assert_eq!(
        run(folder.path(), &["."]),
        (Some(1), expected.to_owned(), String::new())
    );

    let one = "migrations/b.sql:2:3 numbered: Number it. No number.\n";
    let (code, findings, _) = run(folder.path(), &["migrations/b.sql"]);
    assert_eq!((code, &*findings), (Some(1), one));
    assert_eq!(run(folder.path(), &["check.sh"]).0, Some(0));
    assert_eq!(run(folder.path(), &["--no-scripts", "."]).0, Some(0));
}

#[test]
fn other_output_of_a_script_is_one_finding_and_success_is_none() {
    let folder = folder(&with(
        EVERYWHERE,
        &[("check.sh", "echo one\necho two >&2\nexit 3\n")],
    ));
    let expected = "./xfmt.toml:3:8 always: Fix it.\n    one\n    two\n";
    assert_eq!(run(folder.path(), &["."]).1, expected);
    assert_eq!(run(folder.path(), &["check.sh"]).0, Some(0));
    fs::write(folder.path().join("check.sh"), "echo check.sh:1:1 fine\n").unwrap();
    assert_eq!(run(folder.path(), &["."]).0, Some(0));
}

#[test]
fn a_script_sees_formatted_files() {
    let script = "! grep -n '  =' a.py\n";
    let folder = folder(&with(
        EVERYWHERE,
        &[("check.sh", script), ("a.py", "x  = 1\n")],
    ));
    assert_eq!(run(folder.path(), &["--check", "."]).0, Some(1));
    assert_eq!(run(folder.path(), &["."]).0, Some(0));
}

#[test]
fn a_script_that_cannot_start_fails_the_run() {
    for (program, problem) in [
        (
            "scripts/none.sh",
            "There is no `scripts/none.sh` in the repository",
        ),
        ("no-such-program", "isn't installed"),
        ("check.sh", "chmod +x check.sh"),
    ] {
        let settings = EVERYWHERE.replace("[\"sh\", \"check.sh\"]", &format!("\"{program}\""));
        let folder = folder(&with(&settings, &[("check.sh", "exit 0\n")]));
        let (code, _, errors) = run(folder.path(), &["."]);
        assert!(code == Some(2) && errors.contains(problem), "{errors}");
    }
}

#[test]
fn scripts_of_a_repository_inside_another_only_run_when_it_is_named() {
    let files = [
        (".git/HEAD", ""),
        ("inner/.git", ""),
        ("inner/xfmt.toml", EVERYWHERE),
        ("inner/check.sh", "exit 1\n"),
    ];
    let folder = folder(&files);
    assert_eq!(run(folder.path(), &["."]).0, Some(0));
    assert_eq!(run(folder.path(), &["inner"]).0, Some(1));
    assert_eq!(run(folder.path(), &[".", "inner"]).0, Some(1));
}
