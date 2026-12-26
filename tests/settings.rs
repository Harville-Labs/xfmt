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

/// Runs `xfmt --check` on a folder with these files, and returns its exit code and output.
fn check(files: &[(&str, &str)], arguments: &[&str]) -> (Option<i32>, String) {
    let directory = TempDir::new().unwrap();
    for (name, contents) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg("--check")
        .args(arguments)
        .current_dir(directory.path())
        .output()
        .unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.code(), String::from_utf8(text).unwrap())
}

const OVERRIDES: &str = r#"indent-width = 2
limits = { nesting = 1 }

[[override]]
paths = ["/old/", "*.pyi"]
indent-width = 4
limits = { file-lines = 1 }

[[override]]
paths = ["old/new/**"]
line-width = 40
[override.limits]
file-lines = 9
"#;

#[test]
fn the_last_override_that_covers_a_file_wins_for_each_key() {
    let two = "def f(a):\n  return a\n";
    let four = "def f(a):\n    return a\n";
    let narrow =
        "def f(alpha, beta):\n    return max(\n        alpha, beta, alpha, beta, 1\n    )\n";
    let files = [
        ("xfmt.toml", OVERRIDES),
        ("a.py", two),
        ("deep/old/a.py", two),
        ("deep/a.pyi", four),
        ("old/a.py", four),
        ("old/new/a.py", narrow),
    ];
    let too_long = |path| {
        format!(
            "{path}:1:1 file-length: 2 lines, over the limit of 1. Split the file by responsibility.\n"
        )
    };
    let expected = too_long("./deep/a.pyi") + &too_long("./old/a.py");
    assert_eq!(check(&files, &["."]), (Some(1), expected));
    let named = check(&files, &["old/new/a.py", "old/a.py", "a.py"]);
    assert_eq!(named, (Some(1), too_long("old/a.py")));
}

#[test]
fn an_override_says_what_it_lacks() {
    for (settings, expected) in [
        ("paths = []\nindent-width = 2", "needs at least one path"),
        ("paths = [\"a/\"]", "needs a setting to change"),
        ("indent-width = 2", "missing field `paths`"),
        (
            "paths = [\"a/\"]\nindent-width = 9",
            "`indent-width` has to be a number from 1 to 8",
        ),
        (
            "paths = [\"a/\"]\nline-endings = \"lf\"",
            "unknown field `line-endings`",
        ),
    ] {
        let settings = format!("[[override]]\n{settings}\n");
        let (code, output) = check(&[("xfmt.toml", &settings)], &["."]);
        assert_eq!(code, Some(2), "{settings}");
        assert!(output.contains(expected), "{settings}: {output}");
    }
}

#[test]
fn files_with_formatting_off_are_linted_and_never_written() {
    let settings = "[[override]]\npaths = [\"/web/\"]\nformat = false\n";
    let text =
        "import b from 'b'\r\nimport a from 'a'  \r\n\n\nvar x = a(b)  // TODO\r\nexport {x}";
    let files = [
        ("xfmt.toml", settings),
        ("web/a.js", text),
        ("web/broken.py", "def f(:\n\tpass  \n"),
        ("web/run.sh", "if a; then\r\n      b\r\nfi\r\n"),
        ("web/deploy.sql", "SELECT 'a\nb' ;\r\n"),
    ];
    let expected = "web/a.js:5:1 var: ";
    let (code, output) = check(&files, &["web"]);
    assert_eq!(code, Some(1));
    assert!(output.contains(expected), "{output}");
    for quiet in ["format:", "unsorted-imports:"] {
        assert!(!output.contains(quiet), "{output}");
    }

    let directory = TempDir::new().unwrap();
    for (name, contents) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let written = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg("web")
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(written.stdout).unwrap(), output);
    for (name, contents) in files {
        let after = fs::read_to_string(directory.path().join(name)).unwrap();
        assert_eq!(after, contents, "{name}");
    }
}

#[test]
fn a_run_needs_the_version_that_the_settings_ask_for() {
    let own = env!("CARGO_PKG_VERSION");
    let settings = format!("required-version = \"{own}\"\n");
    assert_eq!(
        check(&[("xfmt.toml", &settings)], &["."]),
        (Some(0), String::new())
    );

    let newer = "new-key = 1\nrequired-version = \"99.0.0\"\n\n[[new-table]]\nx = 1\n";
    let (code, output) = check(&[("xfmt.toml", newer), ("a.py", "x = 1  # why\n")], &["."]);
    assert_eq!(code, Some(2));
    for part in [
        &format!("needs xfmt 99.0.0, and this is {own}."),
        "/releases/tag/v99.0.0.",
        "`v99.0.0`",
    ] {
        assert!(output.contains(part), "{part}: {output}");
    }
    assert!(
        !output.contains("new-key") && !output.contains("a.py"),
        "{output}"
    );

    for vague in ["\">=0.2.0\"", "\"0.2\"", "\"v0.2.0\"", "\"\"", "2"] {
        let settings = format!("required-version = {vague}\n");
        let (code, output) = check(&[("xfmt.toml", &settings)], &["."]);
        assert_eq!(code, Some(2));
        assert!(output.contains("one exact version"), "{vague}: {output}");
    }
}

#[test]
fn hashes_and_whole_components_are_checked_on_request() {
    let workflow =
        "on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: a/b@v1\n";
    let component = "<script>\n</script>\n\n<p>a</p>\n<p>b</p>\n";
    let files = [
        (".github/workflows/a.yml", workflow),
        ("a.svelte", component),
    ];
    let of = |settings| check(&[files[0], files[1], ("xfmt.toml", settings)], &["."]).1;
    let is_reported = |text: &str| {
        (
            text.contains("unpinned-version"),
            text.contains("file-length"),
        )
    };
    assert_eq!(is_reported(&of("")), (false, false));
    let asked = of("pin-by-hash = true\nlimits = { component-lines = 4 }\n");
    assert_eq!(is_reported(&asked), (true, true), "{asked}");
}

const LANGUAGES: &str = r#"indent-width = 2
limits = { file-lines = 1 }

[language.python]
indent-width = 4
limits = { file-lines = 9 }
allow = { comment = "The formulas need words." }

[language.typescript]
format = false

[language.shell]
allow = { comment = "Old scripts." }

[[override]]
paths = ["/short/"]
limits = { file-lines = 2 }
"#;

#[test]
fn a_language_has_settings_and_exceptions_of_its_own() {
    let python = "def f(a):  # why\n    b = a\n    return b\n";
    let files = [
        ("xfmt.toml", LANGUAGES),
        ("a.py", python),
        ("short/a.py", python),
        ("a.go", "package a // why\n"),
        ("a.js", "f( 1 ) // why\n"),
        ("run", "#!/bin/sh\n# why\n"),
    ];
    let (code, output) = check(&files, &["."]);
    let lines: Vec<_> = output
        .lines()
        .map(|line| line.split(": ").next().unwrap())
        .collect();
    let expected = [
        "./a.go:1:11 comment",
        "./a.js:1:8 comment",
        "./run:1:1 file-length",
        "./short/a.py:1:1 file-length",
    ];
    assert_eq!((code, lines), (Some(1), expected.to_vec()), "{output}");
}

#[test]
fn a_mistake_in_the_settings_of_a_language_is_explained() {
    for (settings, expected) in [
        (
            "[language.javascript]",
            "`typescript` also covers JavaScript",
        ),
        ("[language.x]", "kotlin, lua, luau, protobuf, python"),
        ("[language.go]\nindent-width = 2", "Go has no width to set"),
        ("[language.rust]\nline-width = 9", "from 40 to 320"),
        (
            "[language.rust]\nallow = { coment = \"a\" }",
            "no rule called `coment`",
        ),
        (
            "[language.rust]\nallow = { comment = \" \" }",
            "needs a reason",
        ),
        ("[language.rust]\nexclude = []", "unknown field `exclude`"),
    ] {
        let (code, output) = check(&[("xfmt.toml", settings)], &["."]);
        assert_eq!(code, Some(2), "{settings}");
        assert!(output.contains(expected), "{settings}: {output}");
    }
}
