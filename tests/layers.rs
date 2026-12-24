#![allow(clippy::unwrap_used)]

mod support;

use std::{path::Path, process::Command};

use self::support::folder;

/// Runs xfmt on some paths, and returns what breaks the layers and the settings.
fn check(folder: &Path, paths: &[&str]) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg("--check")
        .args(paths)
        .current_dir(folder)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let wanted = [
        " core: ",
        " payments: ",
        " import-cycle: ",
        " missing-types: ",
        " stale-setting: ",
    ];
    let lines = stdout.lines();
    let lines = lines.filter(|line| wanted.iter().any(|rule| line.contains(rule)));
    let lines = lines.map(|line| line.trim_start_matches("./").to_owned());
    lines.collect()
}

fn check_all(settings: &str, files: &[(&str, &str)]) -> Vec<String> {
    let own = [(".git/HEAD", ""), ("xfmt.toml", settings)];
    let folder = folder(&[&own, files].concat());
    check(folder.path(), &["."])
}

fn layer(rest: &str) -> String {
    format!(
        "[[layer]]\nname = \"core\"\nmessage = \"Pass the data in.\"\npaths = [\"/core/\"]\n{rest}\n"
    )
}

fn mistake(settings: &str) -> String {
    let folder = folder(&[(".git/HEAD", ""), ("xfmt.toml", settings), ("a.py", "")]);
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .current_dir(folder.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn a_chain_of_imports_is_named_from_the_layer_to_its_end() {
    let settings = layer("never-import = [\"/web/\", \"requests\"]");
    let found = check_all(
        &settings,
        &[
            (
                "core/a.py",
                "from lib import helper\nfrom web import page\n",
            ),
            ("lib/__init__.py", ""),
            ("lib/helper.py", "from lib.net import get\n"),
            ("lib/net.py", "import requests\n"),
            ("web/__init__.py", ""),
            ("web/page.py", "import requests\n"),
        ],
    );
    let expected = [
        "core/a.py:1:6 core: This leads to `requests` through `lib/helper.py`, then `lib/net.py`. Pass the data in.",
        "core/a.py:2:6 core: This imports `web/page.py`. Pass the data in.",
    ];
    assert_eq!(found, expected);
}

#[test]
fn an_import_that_never_runs_is_fine() {
    let settings = layer("never-import = [\"/web/\"]");
    let guarded =
        "from typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from web.page import Page\n";
    let typed =
        "import type { Page } from '../web/page';\nimport { type Other } from '../web/page';\n";
    let files = [
        ("core/a.py", guarded),
        ("core/b.ts", typed),
        ("web/page.py", "class Page: ...\n"),
        (
            "web/page.ts",
            "export interface Page {}\nexport interface Other {}\n",
        ),
    ];
    assert_eq!(check_all(&settings, &files), [""; 0]);
    let lazy = (
        "core/c.py",
        "def load():\n    from web.page import Page\n    return Page()\n",
    );
    let found = check_all(&settings, &[&files[..], &[lazy]].concat());
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("core/c.py:2:10 core: "));
}

#[test]
fn a_name_is_followed_through_the_files_that_pass_it_on() {
    let settings = layer("never-import = [\"/web/\"]");
    let files = [
        ("package.json", "{\"private\": true}"),
        (
            "lib/index.ts",
            "export { a } from './a';\nexport { b } from './b';\n",
        ),
        ("lib/a.ts", "export const a = 1;\n"),
        (
            "lib/b.ts",
            "import { page } from '../web/page';\nexport const b = page;\n",
        ),
        ("web/page.ts", "export const page = 1;\n"),
    ];
    let with = |code: String| {
        check_all(
            &settings,
            &[&files[..], &[("core/a.svelte", &code)]].concat(),
        )
    };
    let script =
        |name| format!("<script lang=\"ts\">\n  import {{ {name} }} from '../lib';\n</script>\n");
    assert_eq!(with(script("a")), [""; 0]);
    let found = with(script("b"));
    assert_eq!(found.len(), 1);
    assert!(found[0].contains(" `web/page.ts` through `lib/index.ts`, then `lib/b.ts`."));
}

#[test]
fn may_import_covers_the_repository_and_leaves_packages_alone() {
    let settings = layer("may-import = [\"/shared/\"]");
    let found = check_all(
        &settings,
        &[
            ("go.mod", "module example.com/app\n"),
            (
                "core/a.go",
                "package core\n\nimport (\n\t\"os\"\n\n\t\"example.com/app/core/inner\"\n\t\"example.com/app/shared\"\n\t\"example.com/app/web\"\n)\n",
            ),
            ("core/inner/a.go", "package inner\n"),
            (
                "shared/a.go",
                "package shared\n\nimport \"example.com/app/web\"\n",
            ),
            ("web/a.go", "package web\n"),
        ],
    );
    assert_eq!(
        found,
        ["core/a.go:8:2 core: This imports `web`. Pass the data in."]
    );
}

#[test]
fn go_packages_are_followed_without_their_tests() {
    let settings = layer("never-import = [\"net\", \"!net/url\"]");
    let files = [
        ("go.mod", "module example.com/app\n"),
        (
            "core/a.go",
            "package core\n\nimport \"example.com/app/lib\"\n",
        ),
        ("lib/a.go", "package lib\n\nimport \"net/url\"\n"),
        ("lib/a_test.go", "package lib\n\nimport \"net/http\"\n"),
    ];
    assert_eq!(check_all(&settings, &files), [""; 0]);
    let more = ("lib/b.go", "package lib\n\nimport \"net/http\"\n");
    let found = check_all(&settings, &[&files[..], &[more]].concat());
    assert_eq!(
        found,
        ["core/a.go:3:8 core: This leads to `net/http` through `lib/b.go`. Pass the data in."]
    );
}

#[test]
fn rust_paths_are_followed_through_modules_and_crates() {
    let settings = "[[layer]]\nname = \"core\"\nmessage = \"Pass the data in.\"\npaths = [\"/crates/core/\"]\nnever-import = [\"std::fs\"]\n";
    let found = check_all(
        settings,
        &[
            ("crates/core/Cargo.toml", "[package]\nname = \"app-core\"\n"),
            (
                "crates/core/src/lib.rs",
                "mod a;\nmod b;\n\npub use a::A;\n",
            ),
            (
                "crates/core/src/a.rs",
                "use std::{fmt, fs::File};\n\npub struct A(pub File);\n\n#[cfg(test)]\nmod tests {\n    use std::fs;\n}\n",
            ),
            (
                "crates/core/src/b.rs",
                "use crate::A;\n\npub fn b() -> A {\n    app_io::read()\n}\n",
            ),
            ("crates/io/Cargo.toml", "[package]\nname = \"app-io\"\n"),
            ("crates/io/src/lib.rs", "mod disk;\n\npub use disk::read;\n"),
            (
                "crates/io/src/disk.rs",
                "pub fn read() {\n    std::fs::read(\"a\");\n}\n",
            ),
        ],
    );
    let expected = [
        "crates/core/src/a.rs:1:16 core: This imports `std::fs::File`. Pass the data in.",
        "crates/core/src/b.rs:4:5 core: This leads to `std::fs::read` through `crates/io/src/lib.rs`, then `crates/io/src/disk.rs`. Pass the data in.",
    ];
    assert_eq!(found, expected);
}

#[test]
fn only_the_owner_imports_what_a_layer_owns() {
    let settings = "[[layer]]\nname = \"payments\"\nmessage = \"Call billing.\"\npaths = [\"/billing/\"]\nowns = [\"stripe\", \"/billing/keys/\"]\n\n[[allow]]\nrule = \"payments\"\npaths = [\"/old/\"]\nreason = \"It goes away.\"\n";
    let found = check_all(
        settings,
        &[
            (
                "billing/pay.py",
                "import stripe\nfrom billing.keys import key\n",
            ),
            ("billing/keys/__init__.py", ""),
            ("billing/keys/key.py", "from billing.keys import other\n"),
            ("billing/keys/other.py", ""),
            ("old/a.py", "import stripe\n"),
            ("web/a.py", "import billing.pay\n"),
            (
                "web/b.py",
                "from billing.keys import key\nfrom stripe import Charge\n",
            ),
        ],
    );
    let expected = [
        "web/b.py:1:6 payments: This imports `billing/keys/key.py`. Call billing.",
        "web/b.py:2:6 payments: This imports `stripe`. Call billing.",
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_run_on_some_files_follows_their_chains_and_reports_only_them() {
    let settings = layer("never-import = [\"requests\"]\nmay-import = [\"/lib/\", \"/gone/\"]");
    let folder = folder(&[
        (".git/HEAD", ""),
        ("xfmt.toml", &settings),
        ("core/a.py", "from lib import one\n"),
        ("core/b.py", "from lib import one\n"),
        ("lib/one.py", "from lib import two\n"),
        ("lib/two.py", "import requests\n"),
    ]);
    let found = check(folder.path(), &["core/a.py", "lib/two.py"]);
    let expected = "core/a.py:1:6 core: This leads to `requests` through `lib/one.py`, then `lib/two.py`. Pass the data in.";
    assert_eq!(found, [expected]);
    let found = check(folder.path(), &["."]);
    assert_eq!(found.len(), 3, "{found:?}");
    let stale = "xfmt.toml:6:24 stale-setting: `/gone/` matches no file. Correct or delete it.";
    assert_eq!(found[2], stale);
}

#[test]
fn cycles_are_reported_when_asked_for_and_only_if_they_run() {
    let files = [
        ("a.py", "import b\n"),
        ("b.py", "from c import d\n"),
        ("c.py", "import a\n\nd = a\n"),
        ("e.py", "import f\n"),
        ("f.py", "def g():\n    import e\n\n    return e\n"),
        ("h.ts", "import { i } from './i';\nexport const h = i;\n"),
        (
            "i.ts",
            "import type { h } from './h';\nexport const i = 1 as typeof h;\n",
        ),
    ];
    assert_eq!(check_all("", &files), [""; 0]);
    let found = check_all("no-import-cycles = true\n", &files);
    assert_eq!(found.len(), 1, "{found:?}");
    let expected = "a.py:1:8 import-cycle: This import comes back to this file: b.py, which imports c.py, which imports a.py.";
    assert!(found[0].starts_with(expected), "{found:?}");
}

#[test]
fn types_are_required_when_asked_for() {
    let files = [("a.py", "def f(a):\n    return a\n\n\nf(1)\n")];
    assert_eq!(check_all("", &files), [""; 0]);
    let found = check_all("require-types = true\n", &files);
    let expected = "a.py:1:5 missing-types: `f` has no types for: `a`, what it returns.";
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with(expected), "{found:?}");
}

#[test]
fn types_of_exported_functions_are_required_when_asked_for() {
    let files = [("a.ts", "export function f(a: string) {\n  return a;\n}\n")];
    assert_eq!(check_all("", &files), [""; 0]);
    let found = check_all("require-types = true\n", &files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("a.ts:1:17 missing-types: "),
        "{found:?}"
    );
}

#[test]
fn a_layer_that_says_nothing_is_a_mistake() {
    for (rest, expected) in [
        ("", "needs `may-import`, `never-import` or `owns`"),
        ("never-import = []", "`never-import` is empty"),
        ("may-import = [\"requests\"]", "use `never-import`"),
        ("owns = [\"../web\"]", "isn't a package or a folder"),
    ] {
        let found = mistake(&layer(rest));
        assert!(found.contains(expected), "{found}");
    }
    let twice = layer("may-import = []").repeat(2);
    assert!(mistake(&twice).contains("the name of two checks"));
}
