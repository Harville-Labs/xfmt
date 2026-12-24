#![allow(clippy::unwrap_used)]

mod support;

use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use self::support::folder;

const COPY: &str = "def total(rows, rate):\n    result = 0\n    for row in rows:\n        if row.is_open:\n            result += row.price * rate\n    return round(result, 2)\n";

/// Long enough for a slow machine, and far too short for work that grows with the square.
const LIMIT: Duration = Duration::from_secs(30);

/// Runs xfmt and returns what it finds with the rules that compare files.
fn check(folder: &Path, paths: &[&str]) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg("--check")
        .args(paths)
        .current_dir(folder)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    let rules = [
        "copied-code",
        "missing-module",
        "missing-export",
        "undeclared-package",
        "dead-code",
        "unused-file",
        "stale-setting",
    ];
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines = stdout.lines().filter(|line| {
        let mut rules = rules.iter();
        rules.any(|rule| line.contains(&format!(" {rule}: ")))
    });
    let lines = lines.map(|line| line.trim_start_matches("./").to_owned());
    lines.collect()
}

/// Checks a whole folder with these files, and returns the places and rules of what it finds.
fn places(files: &[(&str, &str)]) -> Vec<String> {
    let folder = folder(files);
    let lines = check(folder.path(), &["."]).into_iter();
    let places = lines.map(|line| line.split(": ").next().unwrap().to_owned());
    places.collect()
}

/// The same with a marker of a repository, so that public names count too.
fn places_in_repository(files: &[(&str, &str)]) -> Vec<String> {
    places(&[&[(".git/HEAD", "")], files].concat())
}

fn renamed(code: &str) -> String {
    code.replace("total", "sum_open")
        .replace("rows", "orders")
        .replace("row", "order")
        .replace("rate", "tax")
        .replace("result", "amount")
}

const USE: &str = "total([], 1)\nsum_open([], 1)\n";

#[test]
fn a_copy_with_renamed_variables_names_the_first_function() {
    let one = format!("{COPY}\n\n{}\n\n{USE}", renamed(COPY));
    let folder = folder(&[("a.py", &one)]);
    let expected =
        "a.py:9:5 copied-code: Does the same as the function at a.py:1. Keep one and call it.";
    assert_eq!(check(folder.path(), &["."]), [expected]);
    let second = format!("{}\n\n{USE}", renamed(COPY));
    let found = places(&[("a.py", COPY), ("b.py", &second)]);
    assert_eq!(found, ["b.py:1:5 copied-code"]);
    let named_alike = COPY.replace("result", "total");
    let found = places(&[("a.py", COPY), ("b.py", &named_alike), ("c.py", USE)]);
    assert_eq!(found, ["b.py:1:5 copied-code"]);
}

#[test]
fn a_function_that_differs_in_what_it_does_is_no_copy() {
    for (from, to) in [
        ("price", "cost"),
        ("+=", "-="),
        ("2)", "3)"),
        ("round", "floor"),
    ] {
        let other = renamed(&COPY.replace(from, to));
        let files = [("a.py", COPY), ("b.py", &other), ("c.py", USE)];
        assert_eq!(places(&files), Vec::<String>::new(), "{to}");
    }
}

#[test]
fn copies_in_samples_tests_and_generated_files_are_left_alone() {
    let test = "def test_a(rows):\n    first = make(rows)\n    second = make(first)\n    third = join(first, second)\n    assert third == [1, 2, 3]\n";
    let other = test.replace("test_a", "test_b");
    let generated = format!("# DO NOT EDIT\n{COPY}");
    let files = [
        ("a.py", COPY),
        ("examples/b.py", COPY),
        ("c.py", &generated),
        ("test_d.py", test),
        ("test_e.py", &other),
        ("main.py", USE),
    ];
    assert_eq!(places(&files), Vec::<String>::new());
}

#[test]
fn copies_are_found_in_every_language_with_braces() {
    let typescript = "function a(x: number[]) {\n  const y = x.filter(Boolean);\n  const z = y.map((v) => v * 2);\n  return z.reduce((p, q) => p + q, 0) / y.length;\n}\n";
    let go = "package main\n\nfunc a(x []int) int {\n\tt := 0\n\tfor _, v := range x {\n\t\tt += v * 2\n\t}\n\tif t > 10 {\n\t\treturn t - 10\n\t}\n\treturn t\n}\n";
    let rust = "fn a(x: &[u32]) -> u32 {\n    let mut t = 0;\n    for v in x {\n        t += v * 2;\n    }\n    if t > 10 { t - 10 } else { t }\n}\n";
    let c = "int a(int *x, int n) {\n  int t = 0;\n  for (int i = 0; i < n; i++) {\n    t += x[i] * 2;\n  }\n  return t > 10 ? t - 10 : t;\n}\n";
    for (extension, code) in [
        ("ts", typescript),
        ("go", go),
        ("rs", rust),
        ("c", c),
        ("cpp", c),
    ] {
        let other = code
            .replace(" t ", " sum ")
            .replace("\tt ", "\tsum ")
            .replace(" t;", " sum;")
            .replace(" t\n", " sum\n")
            .replace("(v)", "(w)")
            .replace("v *", "w *")
            .replace(" v ", " w ")
            .replace(" _, v ", " _, w ");
        assert_ne!(code, other);
        let names = [format!("a.{extension}"), format!("b.{extension}")];
        let found = places(&[(&names[0], code), (&names[1], &other)]);
        let copies = found.iter().filter(|line| line.ends_with("copied-code"));
        assert_eq!(copies.count(), 1, "{extension}: {found:?}");
    }
}

#[test]
fn many_copies_from_one_file_are_one_finding() {
    let four: String = ["a", "b", "c", "d"]
        .iter()
        .map(|name| COPY.replace("total", name).replace("price", name) + "\n\n")
        .collect();
    let folder = folder(&[("a.py", &four), ("b.py", &four)]);
    let found = check(folder.path(), &["."]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("This and 3 other functions here"),
        "{found:?}"
    );
}

#[test]
fn an_import_of_a_missing_module_or_name_is_reported() {
    let script = "import { missing, there } from './b';\nimport gone from './gone';\nimport type { T } from './b.js';\nmissing(there, gone);\nexport type U = T;\n";
    let python = "from .nothing import thing\nfrom .own import absent, there\nfrom . import own, lost\n\nthing(absent, there, own, lost)\n";
    let found = places(&[
        ("ts/a.ts", script),
        ("ts/b.ts", "export const there = 1;\nexport type T = 1;\n"),
        ("py/__init__.py", ""),
        ("py/a.py", python),
        ("py/own.py", "there = 1\n"),
    ]);
    let expected = [
        "py/a.py:1:6 missing-module",
        "py/a.py:2:18 missing-export",
        "py/a.py:3:20 missing-export",
        "ts/a.ts:1:10 missing-export",
        "ts/a.ts:2:18 missing-module",
    ];
    assert_eq!(found, expected);
}

#[test]
fn names_that_a_file_passes_on_exist() {
    let python = "from .a import one, two, three\n\none(two, three)\n";
    let found = places(&[
        (
            "ts/a.ts",
            "export * from './b';\nexport { two as three } from './c';\n",
        ),
        ("ts/b.ts", "export * from './c';\n"),
        ("ts/c.ts", "export const one = 1, two = 2;\n"),
        (
            "ts/d.ts",
            "import { one, two, three } from './a';\none(two, three);\n",
        ),
        ("py/__init__.py", ""),
        ("py/a.py", "from .b import *\nfrom .c import two\n"),
        ("py/b.py", "one = 1\nif one:\n    three = 3\n"),
        ("py/c.py", "two = 2\n"),
        ("py/d.py", python),
    ]);
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn modules_that_a_build_makes_are_not_missing() {
    let script = "import a from './made/a';\nimport b from './b.gen';\nimport { c } from './$types';\nimport d from './d.css';\na(b, c, d);\n";
    let python = "try:\n    from . import fast\nexcept ImportError:\n    fast = None\n\nfast()\n";
    let found = places_in_repository(&[
        (".gitignore", "made/\n"),
        ("a.ts", script),
        ("d.css", "a {\n  color: red;\n}\n"),
        ("py/__init__.py", ""),
        ("py/a.py", python),
    ]);
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn a_package_has_to_be_in_package_json() {
    let script = "import a from 'left-pad-pro';\nimport b from 'node:fs';\nimport c from 'path';\nimport d from '@acme/ui/button';\nimport e from '~/lib';\nimport f from 'types-only';\nimport g from 'root-tool';\nimport h from 'virtual:x';\nimport i from 'described';\na(b, c, d, e, f, g, h, i);\n";
    let found = places(&[
        (
            "package.json",
            r#"{"workspaces": ["packages/*"], "devDependencies": {"root-tool": "1"}}"#,
        ),
        ("packages/ui/package.json", r#"{"name": "@acme/ui"}"#),
        (
            "packages/app/package.json",
            r#"{"dependencies": {"@acme/ui": "*", "@types/types-only": "1"}}"#,
        ),
        ("packages/app/a.ts", script),
        ("packages/app/env.d.ts", "declare module 'described';\n"),
    ]);
    assert_eq!(found, ["packages/app/a.ts:1:15 undeclared-package"]);
}

#[test]
fn a_package_has_to_be_in_pyproject_toml() {
    let python = "import json\nimport own\nimport requests\nimport yaml\nimport numpy as np\nfrom PIL import Image\n\ntry:\n    import orjson\nexcept ImportError:\n    orjson = None\n\nown.run(json, requests, yaml, np, Image, orjson)\n";
    let project = "[project]\nname = \"x\"\ndependencies = [\"PyYAML>=6\", \"pillow\"]\n[dependency-groups]\ndev = [\"numpy\"]\n";
    let found = places(&[
        ("pyproject.toml", project),
        ("own.py", "def run(*args):\n    return args\n"),
        ("main.py", python),
    ]);
    assert_eq!(found, ["main.py:3:8 undeclared-package"]);
}

#[test]
fn code_that_nothing_uses_is_dead() {
    let python = "def _left(a):\n    return a\n\n\ndef used(a):\n    return a\n\n\ndef unused(a):\n    return a\n\n\n@app.get('/')\ndef route():\n    return used(1)\n";
    let script = "export function left() {}\nexport function taken() {}\n";
    let files = [
        (
            "pyproject.toml",
            "[project]\nname = \"x\"\n[project.scripts]\nx = \"app.a:unused\"\n",
        ),
        ("app/a.py", python),
        ("package.json", r#"{"private": true}"#),
        ("web/a.ts", script),
        ("web/main.ts", "import { taken } from './a';\ntaken();\n"),
        ("web/lonely.ts", "export const a = 1;\n"),
    ];
    let expected = [
        "app/a.py:1:5 dead-code",
        "web/a.ts:1:17 dead-code",
        "web/lonely.ts:1:1 unused-file",
    ];
    assert_eq!(places_in_repository(&files), expected);
    assert_eq!(places(&files[..2]), ["app/a.py:1:5 dead-code"]);
}

#[test]
fn a_run_on_named_files_reports_only_what_it_can_be_sure_of() {
    let importer = "import { gone, there } from './b';\nimport lost from './lost';\nimport pad from 'pad';\nimport own from 'own';\ngone(there, lost, pad, own);\nexport function nobody() {}\n";
    let folder = folder(&[
        (".git/HEAD", ""),
        ("package.json", "{}"),
        ("a.ts", importer),
        ("b.ts", "export * from './c';\nimport './also-lost';\n"),
        ("c.ts", "export const there = 1;\n"),
        ("deep/types.ts", "declare module 'own';\n"),
        ("py/a.py", COPY),
        ("py/b.py", COPY),
    ]);
    let whole = check(folder.path(), &["."]);
    let named = check(folder.path(), &["a.ts", "py/b.py"]);
    let expected: Vec<_> = whole
        .iter()
        .filter(|line| line.starts_with("a.ts") && !line.contains("Nothing"))
        .cloned()
        .collect();
    assert_eq!(expected.len(), 3, "{whole:?}");
    assert_eq!(named, expected);
    assert_eq!(check(folder.path(), &["py/a.py", "py/b.py"]).len(), 1);
    let below = check(&folder.path().join("py"), &["."]);
    assert_eq!(below.len(), 1, "{below:?}");
}

#[test]
fn writing_reports_what_checking_does() {
    let messy = format!("{}\n\n\n\n{COPY}", renamed(COPY));
    let folder = folder(&[("a.py", &messy), ("b.py", USE)]);
    let run = |arguments: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
            .args(arguments)
            .current_dir(folder.path())
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let written = run(&["."]);
    assert!(written.contains("a.py:9:5 copied-code"), "{written}");
    assert_eq!(run(&["--check", "."]), written);
}

#[test]
fn a_project_can_say_what_the_repository_does_not_show() {
    let settings = "used-elsewhere = [\"hook\", \"/plugins/\", \"ghost\", \"/gone/\"]\nprovided-packages = [\"acme_sdk\", \"unheard\"]\n";
    let code =
        "import acme_sdk\n\n\ndef hook():\n    acme_sdk.run()\n\n\ndef left():\n    return 1\n";
    let folder = folder(&[
        (".git/HEAD", ""),
        ("pyproject.toml", "[project]\nname = \"x\"\n"),
        ("xfmt.toml", settings),
        ("a.py", code),
        ("plugins/b.py", "def render():\n    return 1\n"),
    ]);
    let expected = [
        "a.py:8:5 dead-code: Nothing uses the function `left`. Delete it, or list it in `used-elsewhere` if other code does.",
        "xfmt.toml:1:40 stale-setting: No code here has the name `ghost`. Delete this entry.",
        "xfmt.toml:1:49 stale-setting: `/gone/` matches no code. Delete this entry.",
        "xfmt.toml:2:34 stale-setting: No code here imports `unheard`. Delete this entry.",
    ];
    assert_eq!(check(folder.path(), &["."]), expected);
    assert_eq!(check(folder.path(), &["a.py"]), Vec::<String>::new());
}

#[test]
fn a_mistake_in_what_a_project_says_names_the_fix() {
    for (settings, message) in [
        (
            "used-elsewhere = []",
            "`used-elsewhere` is empty. Delete it, or list something.",
        ),
        (
            "used-elsewhere = [\"\"]",
            "`used-elsewhere` takes the names of functions",
        ),
        (
            "used-elsewhere = [\"a b\"]",
            "`used-elsewhere` takes the names of functions",
        ),
        (
            "provided-packages = []",
            "`provided-packages` is empty. Delete it",
        ),
        (
            "provided-packages = [\"a>=1\"]",
            "`provided-packages` takes the names of packages",
        ),
    ] {
        let folder = folder(&[("xfmt.toml", settings), ("a.py", "")]);
        let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
            .args(["--check", "."])
            .current_dir(folder.path())
            .output()
            .unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{settings}: {error}");
        assert!(error.contains(message), "{settings}: {error}");
    }
}

#[test]
fn many_imports_names_and_chains_take_linear_time() {
    let many = 20_000;
    let lines = |line: fn(usize) -> String| (0..many).map(line).collect::<String>();
    let stars: String = (0..60)
        .map(|n| format!("export * from './s{n}';\n"))
        .collect();
    let mut files = vec![
        (".git/HEAD".to_owned(), String::new()),
        ("package.json".to_owned(), "{\"private\": true}".to_owned()),
        (
            "a.ts".to_owned(),
            lines(|n| format!("import {{ a{n} }} from './b';\n")),
        ),
        (
            "b.ts".to_owned(),
            lines(|n| format!("export const other{n} = 1;\n")),
        ),
        (
            "c.ts".to_owned(),
            lines(|n| format!("import c{n} from 'c{n}';\n")),
        ),
        (
            "d.ts".to_owned(),
            "import { gone } from './s0';\ngone();\n".to_owned(),
        ),
        ("e.py".to_owned(), lines(|_| format!("{COPY}\n\n"))),
    ];
    files.extend((0..60).map(|n| (format!("s{n}.ts"), stars.clone())));
    let files: Vec<_> = files
        .iter()
        .map(|(name, text)| (&**name, &**text))
        .collect();
    let folder = folder(&files);
    let start = Instant::now();
    let found = check(folder.path(), &["."]);
    assert!(start.elapsed() < LIMIT, "{:?}", start.elapsed());
    let count = |rule: &str| found.iter().filter(|line| line.contains(rule)).count();
    assert_eq!(count(" missing-export: "), many + 1);
    assert_eq!(count(" undeclared-package: "), many);
    assert_eq!(count(" dead-code: Nothing uses the constant"), many);
}

#[test]
fn public_rust_items_are_dead_only_in_a_crate_that_nobody_can_install() {
    let code = "pub struct Used;\nimpl Used {\n    pub fn idle(&self) {}\n    pub fn busy(&self) {}\n    fn own(&self) {}\n}\nimpl Clone for Used {\n    fn clone(&self) -> Self {\n        Self\n    }\n}\n#[tool]\npub fn exported() {}\n#[derive(Debug)]\npub enum Unused {\n    One,\n}\npub(crate) fn seen_by_the_compiler() {}\npub const LEFT: [u8; 1] = [1];\n";
    let main = "fn main() {\n    a::Used.busy();\n}\n";
    let with = |package: &str, workspace: &str| {
        places_in_repository(&[
            ("Cargo.toml", workspace),
            ("a/Cargo.toml", package),
            ("a/src/error.rs", code),
            ("b/src/main.rs", main),
        ])
    };
    let dead = [
        "a/src/error.rs:3:12 dead-code",
        "a/src/error.rs:15:10 dead-code",
        "a/src/error.rs:19:11 dead-code",
    ];
    let shared = "[package]\nname = \"a\"\npublish.workspace = true\n";
    let root = "[workspace.package]\npublish = false\n";
    assert_eq!(with("[package]\nname = \"a\"\npublish = false\n", ""), dead);
    assert_eq!(with(shared, root), dead);
    assert!(with(shared, "[workspace]\n").is_empty());
    assert!(with("[package]\nname = \"a\"\n", root).is_empty());
}

#[test]
fn a_go_field_that_its_package_never_reads_is_dead() {
    let code = "package a\n\ntype Box struct {\n\tidle int\n\tset int\n\tread int\n\ttagged int `json:\"t\"`\n\tShared int\n\t_ int\n}\n\nfunc New() *Box {\n\tb := &Box{set: 1, read: 2}\n\tb.set = 3\n\treturn b\n}\n";
    let other = "package a\n\nfunc Read(b *Box) int {\n\treturn b.read\n}\n";
    let with = |other: &str| places(&[("a/a.go", code), ("a/b.go", other)]);
    let both = ["a/a.go:4:2 dead-code", "a/a.go:5:2 dead-code"];
    assert_eq!(with(other), both);
    let used = [
        ("var a, b Box\n", &both[..1]),
        (
            "func Same(a, b *Box) bool {\n\treturn *a == *b\n}\n",
            &both[..1],
        ),
        (
            "func Show(b *Box) string {\n\treturn fmt.Sprintf(\"%+v\", b)\n}\n",
            &both[..1],
        ),
        ("type Other Box\n", &[]),
        ("func To(o Other) Box {\n\treturn Box(o)\n}\n", &[]),
        ("var c = &Box{1, 2, 3, 4, 5, 6}\n", &[]),
        ("var c = map[string]*Box{one: {1, 2, 3, 4, 5, 6}}\n", &[]),
        ("import \"C\"\n", &[]),
        ("import \"unsafe\"\n", &[]),
    ];
    for (more, expected) in used {
        assert_eq!(with(&format!("{other}\n{more}")), expected, "{more}");
    }
    let folder = folder(&[("a/a.go", code), ("a/b.go", other)]);
    assert!(check(folder.path(), &["a/a.go"]).is_empty());
}

#[test]
fn broken_go_and_rust_items_take_linear_time() {
    let many = |item: &str| item.repeat(60_000);
    let started = Instant::now();
    places_in_repository(&[
        ("a/a.go", &many("type A struct {\n\ta struct {\n")),
        ("b/b.go", &many("type A [\n")),
        ("c/c.go", &many("type A struct {\n\ta int\n}\n")),
        ("a.rs", &many("impl A ]\n")),
        ("b.rs", &many("pub fn a\n")),
        ("c.rs", &many("pub fn a() {}\n")),
    ]);
    assert!(started.elapsed() < LIMIT);
}
