#![allow(clippy::unwrap_used)]

mod support;

use std::{fs, path::Path, process::Command};

use tempfile::TempDir;

use self::support::folder;

const DEEP: &str = "def f(a):\n    return a\n";
const SHALLOW: &str = "def f(a):\n  return a\n";
const TWO: &str = "indent-width = 2\n";
const NOTE: &str = "a = 1  # why\n";
const ALLOW: &str =
    "[[allow]]\nrule = \"comment\"\npaths = [\"/demo/\"]\nreason = \"It teaches.\"\n";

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

/// The files with a finding, in a run on the whole repository.
fn reported(folder: &TempDir) -> Vec<String> {
    let (_, stdout, stderr) = xfmt(folder.path(), &["--check", "--no-scripts", "."]);
    assert_eq!(stderr, "");
    let lines = stdout.lines();
    let files = lines.map(|line| line.trim_start_matches("./").split(':').next().unwrap());
    files.map(str::to_owned).collect()
}

#[test]
fn an_exception_works_the_same_at_the_root_and_in_the_subfolder() {
    let at_root = ALLOW.replace("/demo/", "/web/demo/");
    for settings in [("xfmt.toml", at_root.as_str()), ("web/xfmt.toml", ALLOW)] {
        let folder = folder(&[
            (".git/HEAD", ""),
            settings,
            ("demo/a.py", NOTE),
            ("web/a.py", NOTE),
            ("web/demo/a.py", NOTE),
        ]);
        assert_eq!(reported(&folder), ["demo/a.py", "web/a.py"], "{settings:?}");
    }
}

#[test]
fn exceptions_of_all_files_around_a_file_add_up() {
    let wide = "[language.python.allow]\ncomment = \"They explain formulas.\"\n";
    let inner = "[[allow]]\nrule = \"file-length\"\npaths = [\"*\"]\nreason = \"It is a list.\"\n";
    let limits = "[limits]\nfile-lines = 1\n";
    let text = "a = 1  # why\nb = 2\n";
    let folder = folder(&[
        (".git/HEAD", ""),
        ("xfmt.toml", limits),
        ("web/xfmt.toml", wide),
        ("web/data/xfmt.toml", inner),
        ("web/data/a.py", text),
        ("web/b.py", text),
    ]);
    assert_eq!(reported(&folder), ["web/b.py"]);
}

#[test]
fn the_closest_settings_win_key_by_key_wherever_xfmt_runs() {
    let files = [
        (".git/HEAD", ""),
        (
            "xfmt.toml",
            "indent-width = 4\n[limits]\nfile-lines = 1\n[language.python]\nindent-width = 4\n",
        ),
        ("web/xfmt.toml", "indent-width = 2\n"),
        ("web/deep/xfmt.toml", "[limits]\nfile-lines = 9\n"),
        ("web/deep/a.py", SHALLOW),
    ];
    let folder = folder(&files);
    for (from, path) in [
        ("", "."),
        ("", "web"),
        ("", "web/deep/a.py"),
        ("web", "deep"),
        ("web/deep", "."),
        ("web/deep", "a.py"),
    ] {
        let (code, stdout, stderr) = xfmt(&folder.path().join(from), &["--check", path]);
        assert_eq!(
            (code, stdout + &stderr),
            (0, String::new()),
            "{from} {path}"
        );
    }
}

#[test]
fn overrides_and_exclusions_start_at_the_folder_of_their_file() {
    let settings =
        "exclude = [\"/old/\"]\n[[override]]\npaths = [\"/legacy/\"]\nindent-width = 2\n";
    let folder = folder(&[
        (".git/HEAD", ""),
        ("web/xfmt.toml", settings),
        ("web/old/a.py", NOTE),
        ("web/legacy/a.py", SHALLOW),
        ("web/a.py", DEEP),
        ("old/a.py", NOTE),
        ("legacy/a.py", SHALLOW),
    ]);
    assert_eq!(reported(&folder), ["legacy/a.py", "old/a.py"]);
    let (code, stdout, _) = xfmt(folder.path(), &["--check", "web/old/a.py"]);
    assert_eq!((code, stdout.as_str()), (0, ""));
}

#[test]
fn a_check_and_a_layer_of_the_project_can_be_allowed_in_a_subfolder() {
    let root = "[[check]]\nname = \"no-print\"\nmessage = \"Log it.\"\npaths = [\"*.py\"]\nforbid = \"print(...)\"\nbad = \"print(1)\"\ngood = \"log(1)\"\n[[layer]]\nname = \"offline\"\nmessage = \"Stay offline.\"\npaths = [\"*.py\"]\nnever-import = [\"socket\"]\n";
    let allow =
        |rule| format!("[[allow]]\nrule = \"{rule}\"\npaths = [\"*\"]\nreason = \"It may.\"\n");
    let inner = allow("no-print") + &allow("offline");
    let text = "import socket\n\nprint(socket)\n";
    let folder = folder(&[
        (".git/HEAD", ""),
        ("xfmt.toml", root),
        ("web/xfmt.toml", &inner),
        ("web/a.py", text),
        ("api/a.py", text),
    ]);
    assert_eq!(reported(&folder), ["api/a.py", "api/a.py"]);
}

#[test]
fn a_mistake_in_a_subfolder_stops_the_run_and_leaves_its_files_alone() {
    for (settings, expected) in [
        (
            "required-version = \"0.9.0\"\n",
            "`required-version` holds for the whole repository. Move it to",
        ),
        (
            "[[check]]\nname = \"a\"\n",
            "`check` holds for the whole repository. Move it to",
        ),
        ("indent = 2\n", "unknown field `indent`"),
        (
            "[[allow]]\nrule = \"none\"\npaths = [\"*\"]\nreason = \"a\"\n",
            "There is no rule called `none`",
        ),
    ] {
        for path in [".", "web", "web/deep", "web/deep/a.py"] {
            let folder = folder(&[
                (".git/HEAD", ""),
                ("a.py", DEEP),
                ("web/xfmt.toml", settings),
                ("web/deep/a.py", "a  = 1\n"),
            ]);
            let (code, stdout, stderr) = xfmt(folder.path(), &[path]);
            assert_eq!((code, stdout.as_str()), (2, ""), "{path}");
            assert!(stderr.contains("web/xfmt.toml: "), "{path}: {stderr}");
            assert!(stderr.contains(expected), "{path}: {stderr}");
            let text = fs::read_to_string(folder.path().join("web/deep/a.py")).unwrap();
            assert_eq!(text, "a  = 1\n", "{path}");
            let (code, stdout, stderr) = xfmt(folder.path(), &["a.py"]);
            assert_eq!((code, stdout + &stderr), (0, String::new()));
        }
    }
}
