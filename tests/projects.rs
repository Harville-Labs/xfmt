#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, process::Command};

use tempfile::TempDir;

const DEEP: &str = "def f(a):\n    return a\n";
const SHALLOW: &str = "def f(a):\n  return a\n";
const TWO: &str = "indent-width = 2\n";

fn folder(files: &[(&str, &str)]) -> TempDir {
    let folder = TempDir::new().unwrap();
    for (name, contents) in files {
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    folder
}

/// Runs xfmt and returns its exit code, its findings, and what else it says.
fn xfmt(folder: &Path, arguments: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

fn read(folder: &TempDir, name: &str) -> String {
    fs::read_to_string(folder.path().join(name)).unwrap()
}

#[test]
fn a_file_gets_the_settings_at_the_root_wherever_xfmt_runs() {
    for repository in [&[(".git/HEAD", "")][..], &[]] {
        let files = [("xfmt.toml", TWO), ("src/deep/a.py", SHALLOW)];
        let folder = folder(&[repository, &files].concat());
        let absolute = folder.path().join("src/deep/a.py");
        for (from, path) in [
            ("", "."),
            ("", "src/deep/a.py"),
            ("src", "."),
            ("src", "deep/a.py"),
            ("src/deep", "../../src"),
            ("/", absolute.to_str().unwrap()),
        ] {
            let from = folder.path().join(from);
            let (code, stdout, stderr) = xfmt(&from, &["--check", path]);
            assert_eq!((code, stderr.as_str()), (0, ""), "{path}: {stdout}");
        }
    }
}

#[test]
fn settings_above_a_repository_do_not_reach_into_it() {
    let folder = folder(&[
        ("xfmt.toml", TWO),
        ("repo/.git/HEAD", ""),
        ("repo/a.py", DEEP),
    ]);
    for path in [".", "repo", "repo/a.py"] {
        let (code, stdout, _) = xfmt(folder.path(), &["--check", path]);
        assert_eq!(code, 0, "{path}: {stdout}");
    }
}

#[test]
fn settings_below_the_root_stop_the_run_and_say_where_they_belong() {
    let files = [
        (".git/HEAD", ""),
        ("xfmt.toml", ""),
        ("a.py", SHALLOW),
        ("web/xfmt.toml", TWO),
        ("web/a.py", SHALLOW),
        ("web/deep/a.py", SHALLOW),
        ("web/deep/xfmt.toml", TWO),
    ];
    for path in [".", "web", "web/a.py", "web/deep", "web/xfmt.toml"] {
        let folder = folder(&files);
        let (code, stdout, stderr) = xfmt(folder.path(), &[path]);
        assert_eq!((code, stdout.as_str()), (2, ""), "{path}");
        assert!(stderr.contains("web"), "{path}: {stderr}");
        assert!(
            stderr.contains("Move these settings into") && stderr.contains("`paths = [\"/web/"),
            "{path}: {stderr}"
        );
        assert_eq!(read(&folder, "web/a.py"), SHALLOW, "{path}");
        assert_eq!(read(&folder, "web/deep/a.py"), SHALLOW, "{path}");
    }
    let folder = folder(&files);
    let (code, stdout, stderr) = xfmt(folder.path(), &["a.py"]);
    assert_eq!((code, stdout + &stderr), (0, String::new()));
}

#[test]
fn settings_in_a_folder_that_xfmt_leaves_alone_do_not_matter() {
    let folder = folder(&[
        (".git/HEAD", ""),
        (".gitignore", "ignored/\n"),
        ("xfmt.toml", "exclude = [\"/old/\"]\n"),
        ("old/xfmt.toml", TWO),
        ("old/a.py", SHALLOW),
        ("ignored/xfmt.toml", TWO),
        ("node_modules/x/xfmt.toml", TWO),
        ("node_modules/x/a.py", SHALLOW),
    ]);
    for path in [".", "old", "old/a.py", "node_modules/x/a.py"] {
        let (code, stdout, stderr) = xfmt(folder.path(), &[path]);
        assert_eq!((code, stdout + &stderr), (0, String::new()), "{path}");
    }
    assert_eq!(read(&folder, "old/a.py"), SHALLOW);
}

#[test]
fn each_repository_of_a_run_gets_its_own_settings() {
    let files = [
        ("one/.git/HEAD", ""),
        ("one/xfmt.toml", TWO),
        ("one/a.py", SHALLOW),
        ("one/nested/.git", "gitdir: elsewhere\n"),
        ("one/nested/a.py", DEEP),
        ("two/.git/HEAD", ""),
        ("two/xfmt.toml", "[limits]\nfile-lines = 1\n"),
        ("two/a.py", DEEP),
    ];
    let folder = folder(&files);
    let too_long = "two/a.py:1:1 file-length: 2 lines, over the limit of 1.";
    for paths in [
        &["one", "two"][..],
        &["two", "one"],
        &["two/a.py", "one/a.py", "one/nested/a.py"],
        &["one/nested/a.py", "one", "two"],
        &["."],
    ] {
        let (code, stdout, stderr) = xfmt(folder.path(), &[&["--check"], paths].concat());
        assert_eq!((code, stderr.as_str()), (1, ""), "{paths:?}");
        assert_eq!(stdout.lines().count(), 1, "{paths:?}: {stdout}");
        assert!(stdout.contains(too_long), "{paths:?}: {stdout}");
    }
}

#[test]
fn a_repository_that_git_ignores_is_not_searched() {
    let folder = folder(&[
        (".git/HEAD", ""),
        (".gitignore", "worktrees/\n"),
        ("worktrees/one/.git", "gitdir: elsewhere\n"),
        ("worktrees/one/a.py", "# why\n"),
    ]);
    let (code, stdout, _) = xfmt(folder.path(), &["."]);
    assert_eq!((code, stdout.as_str()), (0, ""));
}

#[test]
fn a_mistake_in_one_repository_stops_the_run_before_any_other_changes() {
    let folder = folder(&[
        ("one/.git/HEAD", ""),
        ("one/a.py", "a  = 1\n"),
        ("two/.git/HEAD", ""),
        ("two/xfmt.toml", "indent = 2\n"),
    ]);
    let (code, _, stderr) = xfmt(folder.path(), &["one", "two"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("unknown field `indent`"), "{stderr}");
    assert_eq!(read(&folder, "one/a.py"), "a  = 1\n");
}

#[test]
fn rules_go_by_the_folders_from_the_root_wherever_xfmt_runs() {
    let print = "for (const a of [1]) {\n  console.log(a);\n}\n";
    let imports = "import own\nimport requests\n\nown.a(requests)\n";
    let folder = folder(&[
        (".git/HEAD", ""),
        ("scripts/tools/a.ts", print),
        ("app/a.ts", print),
        ("own.py", ""),
        ("app/a.py", imports),
        ("app/lib.rs", "#[cfg(test)]\nmod checks;\n"),
        (
            "app/checks.rs",
            "fn first(all: &[u8]) -> u8 {\n    *all.first().unwrap()\n}\n",
        ),
    ]);
    let run = |from: &str, path: &str| {
        let (_, stdout, _) = xfmt(&folder.path().join(from), &["--check", path]);
        let lines = stdout
            .lines()
            .map(|line| line.trim_start_matches("./").to_owned());
        lines.collect::<Vec<_>>()
    };
    assert_eq!(run("scripts/tools", "."), Vec::<String>::new());
    assert_eq!(run("scripts/tools", "a.ts"), Vec::<String>::new());
    let found = run("app", ".");
    let from_root = run("", ".");
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(
        found
            .iter()
            .map(|line| format!("app/{line}"))
            .collect::<Vec<_>>(),
        from_root
    );
}
