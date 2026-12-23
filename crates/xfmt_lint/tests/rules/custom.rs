use std::{
    path::Path,
    time::{Duration, Instant},
};

use xfmt_lint::{Forbidden, Linter, Place};
use xfmt_syntax::{Scanner, for_path};

/// Returns where a text breaks a check.
fn offsets(path: &str, check: &Forbidden, source: &str) -> Vec<usize> {
    let path = Path::new(path);
    let (_, syntax) = for_path(path).unwrap();
    let mut spans = Vec::new();
    Scanner::new(syntax).scan(source.as_bytes(), |span| spans.push(span));
    let place = Place {
        path,
        syntax,
        source: source.as_bytes(),
        spans: &spans,
        summary: None,
    };
    let mut found = Vec::new();
    Linter::default().find_forbidden(place, &[check], |_, at| found.push(at));
    found
}

/// Returns the rest of the line at each place that breaks a check.
fn found(path: &str, check: &Forbidden, source: &str) -> Vec<String> {
    let rest = |at: usize| source[at..].lines().next().unwrap().to_owned();
    offsets(path, check, source).into_iter().map(rest).collect()
}

fn code(path: &str, pattern: &str) -> Result<Forbidden, String> {
    let (_, syntax) = for_path(Path::new(path)).unwrap();
    Forbidden::code(&mut Linter::default(), &[pattern], &[syntax])
}

fn modules(path: &str, names: &[&str]) -> Forbidden {
    let (_, syntax) = for_path(Path::new(path)).unwrap();
    Forbidden::modules(names, &[syntax]).unwrap()
}

fn assert_pattern(path: &str, pattern: &str, matching: &[&str], others: &[&str]) {
    let check = code(path, pattern).unwrap();
    for source in matching {
        let count = found(path, &check, source).len();
        assert_eq!(count, 1, "`{pattern}` should match:\n{source}");
    }
    for source in others {
        let count = found(path, &check, source).len();
        assert_eq!(count, 0, "`{pattern}` shouldn't match:\n{source}");
    }
}

#[test]
fn a_pattern_matches_code_whatever_its_layout_and_never_text() {
    let matching = [
        "print(x)",
        "print()",
        "print (\n  a,\n  (b, c),\n)",
        "x = [print(1)]",
    ];
    let others = ["x = 'print(1)'", "# print(1)\n", "printer(1)", "print = 1"];
    assert_pattern("a.py", "print(...)", &matching, &others);
}

#[test]
fn a_call_of_a_name_is_not_a_method_or_a_definition() {
    let others = ["console.print(x)", "def print(x): pass"];
    assert_pattern("a.py", "print(...)", &["builtins; print(x)"], &others);
    assert_pattern("a.py", ".print(...)", &["console.print(x)"], &["print(x)"]);
    let spread = ["f(...load(x))", "std::load(x)"];
    assert_pattern(
        "a.ts",
        "load(...)",
        &spread,
        &["a?.load(x)", "function load(x) {}"],
    );
    assert_pattern("a.c", "free(...)", &["free(p);"], &["p->free(p);"]);
    let dotted = ["datetime.datetime.utcnow()"];
    assert_pattern("a.py", "datetime.utcnow()", &dotted, &["utcnow()"]);
}

#[test]
fn dots_between_commas_stand_for_whole_arguments() {
    let matching = [
        "open('w')",
        "open(p, \"w\")",
        "open(f(a, b), 'w', encoding='utf-8')",
        "open(\n    p,\n    'w',\n)",
    ];
    let others = ["open(p, 'r')", "open(p, 'x' + 'w')", "open(p, mode('w'))"];
    assert_pattern("a.py", "open(..., 'w', ...)", &matching, &others);
    let others = ["f(a)", "f(b, a)", "f(a, b, c)", "f((a, b))"];
    assert_pattern(
        "a.py",
        "f(a, b)",
        &["f(a, b)", "f(\n    a,\n    b,\n)"],
        &others,
    );
}

#[test]
fn a_string_in_a_pattern_stands_for_any_kind_of_string() {
    let matching = [
        "fetch('https://a')",
        "fetch(`https://${a}/b`)",
        "fetch(\"https://\")",
    ];
    let others = ["fetch('http://a')", "fetch(url)", "fetch(a + 'https://b')"];
    assert_pattern("a.ts", "fetch(\"https://...\")", &matching, &others);
    let matching = [
        "log(f'{a} b')",
        "log('a ' f'{f(1, \"x\")}' 'b')",
        "log(rf\"{a!r:>{b}}\")",
    ];
    assert_pattern("a.py", "log(f'...')", &matching, &["log('a')", "log(a)"]);
    assert_pattern(
        "a.py",
        "log('a...b')",
        &["log('a' 'x' 'b')"],
        &["log('a', 'b')"],
    );
}

#[test]
fn dots_outside_brackets_stay_in_the_statement() {
    let matching = [
        "const a = load()\n  .then(b)\n  .unwrap()",
        "const a = { b: 1 }.unwrap()",
    ];
    let others = [
        "const a = 1;\nb.unwrap()",
        "const a = 1\nb.unwrap()",
        "f(const a = 1).unwrap()",
    ];
    assert_pattern("a.ts", "const a ... .unwrap()", &matching, &others);
}

#[test]
fn a_pattern_reads_markup_scripts_and_data() {
    let component =
        "<script lang=\"ts\">\n  log(1)\n</script>\n\n<p>{log(2)}</p>\n<!-- log(3) -->\n";
    let check = code("a.svelte", "log(...)").unwrap();
    assert_eq!(
        found("a.svelte", &check, component),
        ["log(1)", "log(2)}</p>"]
    );
    let style = ["<style>\np { color: red }\n</style>"];
    assert_pattern("a.vue", "<style", &style, &["<!-- <style> -->"]);
    let package = ["{\"dependencies\": {\"eslint-plugin-a\": \"1\"}}"];
    let script = ["{\"scripts\": {\"lint\": \"eslint\"}}"];
    assert_pattern("package.json", "\"eslint...\":", &package, &script);
    assert_pattern(
        "a.toml",
        "p256",
        &["p256.workspace = true"],
        &["name = 'p256'", "p2567 = 1"],
    );
    let workflow = "steps:\n  - run: |\n      # pip install a\n      pip install b\n";
    let check = code(".github/workflows/a.yml", "pip install").unwrap();
    assert_eq!(
        found(".github/workflows/a.yml", &check, workflow),
        ["pip install b"]
    );
}

#[test]
fn a_pattern_that_can_never_work_is_an_error() {
    for (pattern, problem) in [
        ("print(", "bracket"),
        ("print)", "bracket"),
        ("f(]", "bracket"),
        ("...", "starts with"),
        ("... a", "starts with"),
        ("", "no code"),
        ("a....b()", "more than three dots"),
        ("a # b", "comment"),
        ("f'{a}'", "placeholder"),
        (&"(".repeat(2000), "longer"),
    ] {
        let error = code("a.py", pattern).err().unwrap();
        assert!(error.contains(problem), "{pattern}: {error}");
    }
}

#[test]
fn python_imports_of_a_module_are_found_however_they_are_written() {
    let check = modules("a.py", &["acme.billing", "/src/acme/old"]);
    for source in [
        "import acme.billing",
        "import os, acme.billing.tax as tax",
        "from acme.billing import total",
        "from acme import (\n    billing,\n)",
        "from ..billing.tax import rate",
        "from .. import billing",
        "from ..old import x",
        "def f():\n    import acme.billing",
    ] {
        let count = found("src/acme/shop/a.py", &check, source).len();
        assert_eq!(count, 1, "{source}");
    }
    for source in [
        "import acme",
        "import acme.billings",
        "from acme import shop",
        "from .billing import x",
        "from other.acme import billing",
        "x = 'import acme.billing'",
    ] {
        let count = found("src/acme/shop/a.py", &check, source).len();
        assert_eq!(count, 0, "{source}");
    }
}

#[test]
fn script_and_go_imports_of_a_module_are_found_however_they_are_written() {
    let check = modules("a.ts", &["@acme/db", "$lib/server", "/src/server"]);
    for source in [
        "import { a } from '@acme/db'",
        "import type { A } from \"@acme/db/types\"",
        "const a = require('@acme/db')",
        "const a = await import('@acme/db')",
        "export * from '@acme/db'",
        "import '$lib/server/env'",
        "import { a } from '../server/index.js'",
        "import { a } from '../server.ts'",
    ] {
        assert_eq!(found("src/web/a.ts", &check, source).len(), 1, "{source}");
        let component = format!("<script lang=\"ts\">\n  {source}\n</script>\n");
        let check = modules("a.svelte", &["@acme/db", "$lib/server", "/src/server"]);
        assert_eq!(
            found("src/web/a.svelte", &check, &component).len(),
            1,
            "{source}"
        );
    }
    for source in [
        "import a from '@acme/dbs'",
        "import a from './server'",
        "import a from 'src/server'",
    ] {
        assert_eq!(found("src/web/a.ts", &check, source).len(), 0, "{source}");
    }
    let check = modules("a.go", &["k8s.io", "example.com/app/internal"]);
    let source = "package a\n\nimport \"k8s.io/api\"\nimport (\n\t\"os\"\n\tx \"example.com/app/internal/b\"\n\t\"example.com/app/crew\"\n)\n\nvar a = \"k8s.io\"\n";
    let expected = ["\"k8s.io/api\"", "\"example.com/app/internal/b\""];
    assert_eq!(found("a.go", &check, source), expected);
}

#[test]
fn a_module_that_no_import_can_name_is_an_error() {
    let (_, python) = for_path(Path::new("a.py")).unwrap();
    let (_, rust) = for_path(Path::new("a.rs")).unwrap();
    for name in ["", "/", "../a", "a b", "a.*"] {
        assert!(Forbidden::modules(&[name], &[python]).is_err(), "{name}");
    }
    let error = Forbidden::modules(&["a"], &[rust]).err().unwrap();
    assert!(
        error.contains("For Rust, write the import as a pattern"),
        "{error}"
    );
}

#[test]
fn hostile_patterns_and_files_take_linear_time() {
    let many = 20_000;
    let deep = format!("{}{}", "f(".repeat(many), ")".repeat(many));
    let files = [
        deep.clone(),
        "f(".repeat(many),
        format!("{}{}", "f(a, ".repeat(many), ")]".repeat(many)),
        "a ".repeat(many),
        "a = ".repeat(many) + "1",
        format!("{}{}", " ".repeat(many), "a, ".repeat(many)),
        "'a' ".repeat(many),
        format!("f'{}'", "{a}".repeat(many)),
        format!("f({})", "f'{a}' ".repeat(many)),
        format!("f({})", "a, ".repeat(many)),
        "a (a) ".repeat(many),
        "import a.b; ".repeat(many),
    ];
    let patterns = [
        "f(... f(... f(... b ...) ...) ...)",
        "f(..., a, ..., a, ..., b, ...)",
        "a ... a ... b",
        "a ... (... b)",
        "f('a...a...b')",
        "'a...b'",
        "f(...) ... b",
    ];
    let (_, python) = for_path(Path::new("a.py")).unwrap();
    let checks = [
        Forbidden::code(&mut Linter::default(), &patterns, &[python]).unwrap(),
        modules("a.py", &["a.b"]),
    ];
    for source in &files {
        for check in &checks {
            let start = Instant::now();
            offsets("a.py", check, &format!("{source}\nb\n"));
            let taken = start.elapsed();
            assert!(
                taken < Duration::from_secs(2),
                "{taken:?}: {}",
                &source[..40]
            );
        }
    }
}
