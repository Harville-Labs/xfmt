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
        ("message = \"Use the logger.\"\n", "", "needs a `message`"),
        (
            "forbid =",
            "timeout = 9\nforbid =",
            "Only a check with `run`",
        ),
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
    let nothing = NUMBERED.replace("[\"sh\", \"check.sh\"]", "\" \"");
    for (settings, problem) in [
        (twice, "is the name of two checks"),
        (nothing, "Write a command, such as `uv run ty check`"),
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

const TYPES: &str = "[[check]]\nname = \"types\"\nrun = \"RUN\"\n";

#[test]
fn a_shell_reads_a_command_and_the_tool_speaks_for_itself() {
    let command = "test -f a.py && echo 'a.py:1:5: Not an int.' | cat >&2; false";
    let settings = TYPES.replace("RUN", command);
    let folder = folder(&with(&settings, &[("a.py", "x = 1\n")]));
    let expected = "./a.py:1:5 types: Not an int.\n";
    let result = (Some(1), expected.to_owned(), String::new());
    assert_eq!(run(folder.path(), &["."]), result);

    let settings = TYPES.replace("RUN", "echo Broken && exit 3");
    fs::write(folder.path().join("xfmt.toml"), settings).unwrap();
    let expected = "./xfmt.toml:2:8 types: `echo Broken && exit 3` failed.\n    Broken\n";
    assert_eq!(run(folder.path(), &["."]).1, expected);
}

#[test]
fn a_command_runs_in_its_directory() {
    let settings = TYPES.replace(
        "RUN\"",
        "echo 'src/a.py(1,2): No.' && false\"\ndirectory = \"web\"",
    );
    let folder = folder(&with(&settings, &[("web/src/a.py", "x = 1\n")]));
    let expected = "./web/src/a.py:1:2 types: No.\n";
    assert_eq!(run(folder.path(), &["."]).1, expected);
}

#[test]
fn a_command_that_cannot_run_or_takes_too_long_fails_the_run() {
    for (settings, problem) in [
        (
            "no-such-program --all\"",
            "`no-such-program --all` can't run",
        ),
        (
            "true && true\"\ndirectory = \"none\"",
            "There is no folder `none`",
        ),
        ("true && true\"\ndirectory = \"../a\"", "below the root"),
        ("exec sleep 20\"\ntimeout = 1", "stopped after 1 seconds"),
        ("true && true\"\ntimeout = 0", "a number of seconds"),
    ] {
        let settings = TYPES.replace("RUN\"", settings);
        let folder = folder(&with(&settings, &[]));
        let (code, _, errors) = run(folder.path(), &["."]);
        assert!(code == Some(2) && errors.contains(problem), "{errors}");
    }
}

#[test]
fn only_the_named_checks_run_and_nothing_changes() {
    let types = TYPES.replace("RUN", "echo 'a.py:1:1: Bad.' && false");
    let other = "\n[[check]]\nname = \"slow\"\nrun = \"touch ran && false\"\n";
    let source = "x  = 1\nbreakpoint()\n";
    let files = [("a.py", source)];
    let folder = folder(&with(&[&*types, other].concat(), &files));
    let (code, findings, _) = run(folder.path(), &["--only", "types"]);
    assert_eq!((code, &*findings), (Some(1), "./a.py:1:1 types: Bad.\n"));
    assert!(!folder.path().join("ran").exists());
    let text = fs::read_to_string(folder.path().join("a.py")).unwrap();
    assert_eq!(text, source);

    let (_, findings, _) = run(folder.path(), &["--only", "format", "--only", "slow"]);
    assert_eq!(findings.lines().count(), 2, "{findings}");
    let (_, findings, _) = run(folder.path(), &["--check", "--skip", "slow"]);
    assert!(
        findings.contains(" debug: ") && !findings.contains(" slow: "),
        "{findings}"
    );
    let (code, _, errors) = run(folder.path(), &["--check", "--skip", "debug"]);
    assert!(
        code == Some(2) && errors.contains("no check `debug`"),
        "{errors}"
    );
    let (code, _, errors) = run(folder.path(), &["--only", "typos"]);
    assert!(
        code == Some(2) && errors.contains("no check `typos`"),
        "{errors}"
    );
}

#[test]
fn a_tool_repairs_files_before_it_judges_them() {
    let settings = "[[check]]\nname = \"swift\"\nrun = \"grep -n bad a.swift && exit 1 || true\"\nfix = \"sed s/bad/good/ a.swift > b && cp b a.swift\"\n";
    let folder = folder(&with(settings, &[("a.swift", "let bad = 1\n")]));
    let (code, findings, _) = run(folder.path(), &["--check", "."]);
    assert!(
        code == Some(1) && findings.contains(" swift: "),
        "{findings}"
    );
    let (code, _, _) = run(folder.path(), &["--no-scripts", "."]);
    assert_eq!(code, Some(0));
    assert_eq!(
        fs::read_to_string(folder.path().join("a.swift")).unwrap(),
        "let bad = 1\n"
    );
    let (code, findings, errors) = run(folder.path(), &["."]);
    assert_eq!(
        (code, findings.as_str(), errors.as_str()),
        (Some(0), "", "")
    );
    assert_eq!(
        fs::read_to_string(folder.path().join("a.swift")).unwrap(),
        "let good = 1\n"
    );
}

#[test]
fn only_a_named_exception_hides_what_a_command_finds() {
    let settings =
        "exclude = [\"/old/\"]\n\n[[check]]\nname = \"banned\"\nrun = \"! grep -rn P256 old\"\n";
    let files = [("old/a.swift", "let key = P256()\n")];
    let excluded = folder(&with(settings, &files));
    let (code, findings, _) = run(excluded.path(), &["--check", "."]);
    assert_eq!(code, Some(1), "{findings}");
    assert!(findings.contains("old/a.swift:1:1 banned: "), "{findings}");
    let allow =
        "\n[[allow]]\nrule = \"banned\"\npaths = [\"/old/\"]\nreason = \"It predates the rule.\"\n";
    let settings = [settings, allow].concat();
    let allowed = folder(&with(&settings, &files));
    assert_eq!(run(allowed.path(), &["--check", "."]).0, Some(0));
}
