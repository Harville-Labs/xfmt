#![allow(clippy::unwrap_used)]

mod support;

use std::process::Command;

use self::support::folder;

/// Checks a whole repository with these files, and returns where it finds a second version.
fn versions(files: &[(&str, &str)]) -> Vec<String> {
    let folder = folder(&[&[(".git/HEAD", "")], files].concat());
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(["--check", "."])
        .current_dir(folder.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines = stdout
        .lines()
        .filter(|line| line.contains(" duplicate-version: "));
    let places = lines.map(|line| {
        line.trim_start_matches("./")
            .split(' ')
            .next()
            .unwrap()
            .to_owned()
    });
    places.collect()
}

fn python(first: &str, second: &str) -> String {
    format!("def {first}(a):\n    return a\n\n\ndef {second}(a):\n    return a + 1\n")
}

#[test]
fn a_function_next_to_its_older_version_is_reported() {
    for second in ["total_v2", "total_new", "total_old", "legacy_total"] {
        let code = python("sum_total", &second.replace("total", "sum_total"));
        assert_eq!(versions(&[("a.py", &code)]), ["a.py:5:5"], "{second}");
    }
    let script = "export function sum(a: number) {\n  return a;\n}\nexport function sumV2(a: number) {\n  return a + 1;\n}\n";
    assert_eq!(versions(&[("a.ts", script)]), ["a.ts:4:17"]);
    let alias = "def new_total(a):\n    return a\n\n\nold_total = new_total\n";
    assert_eq!(versions(&[("a.py", alias)]), ["a.py:5:1"]);
}

#[test]
fn versions_that_are_no_leftovers_are_fine() {
    for (first, second) in [
        ("uuid", "uuid_v4"),
        ("total", "total_open"),
        ("total_v1", "total_v2"),
        ("rows", "new_rows"),
    ] {
        let code = python(first, second);
        assert_eq!(versions(&[("a.py", &code)]), [""; 0], "{second}");
    }
    let code = python("total", "total_v2");
    let route = code.replace("def total_v2", "@app.get(\"/v2/total\")\ndef total_v2");
    assert_eq!(versions(&[("a.py", &route)]), [""; 0]);
    let library = "[project]\nname = \"a\"\n\n[build-system]\nrequires = [\"hatchling\"]\n";
    assert_eq!(
        versions(&[("a.py", &code), ("pyproject.toml", library)]),
        [""; 0]
    );
    assert_eq!(versions(&[("tests/test_a.py", &code)]), [""; 0]);
}
