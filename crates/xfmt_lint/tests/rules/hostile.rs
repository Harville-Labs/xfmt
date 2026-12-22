use std::time::{Duration, Instant};

use crate::support::{findings, lint};

const LIMIT: Duration = Duration::from_secs(5);

fn finishes(path: &str, source: &str) {
    let start = Instant::now();
    findings(path, source);
    let taken = start.elapsed();
    assert!(taken < LIMIT, "{path} took {taken:?}: {}", &source[..40]);
}

#[test]
fn deep_or_repetitive_python_takes_linear_time_and_no_stack() {
    let many = 100_000;
    for source in [
        format!("x = {}{}\n", "(".repeat(many), ")".repeat(many)),
        format!("x = {}\n", "[".repeat(many)),
        format!("x = {}1\n", "lambda: ".repeat(many)),
        format!("x = {}1{}\n", "[y for y in ".repeat(many), "]".repeat(many)),
        format!("x = {}1\n", "not ".repeat(many)),
        format!("x = {}1{}\n", "not (".repeat(many), ")".repeat(many)),
        format!("x = f\"{}\"\n", "{x:".repeat(many)),
        format!("x = f\"{}\"\n", "{f'".repeat(many)),
        format!("try:\n x = 1\n{}", "except Exception: x = 1\n".repeat(many)),
        format!("def f():\n{}", " x = 1\n".repeat(many)),
        format!("x = {{{}}}\n", "1: 1, ".repeat(many)),
        format!("{}\n", "x = ".repeat(many) + "1"),
        "if x:\n".to_owned()
            + &(1..1500)
                .map(|depth| " ".repeat(depth) + "class x:\n")
                .collect::<String>(),
    ] {
        finishes("a.py", &source);
    }
}

#[test]
fn every_prefix_of_a_file_is_read_without_failing() {
    let source = "@a\nasync def f[T: int](x: 'A' = {1: 2}, *y, **z) -> B:\n    try:\n        return f\"{x!r:>{y}} {{\" is not None\n    except (A, B) as e:\n        match e:\n            case {'a': [b, *c]} if d: pass\n    finally:\n        from a.b import (c as d, e)\nimport g.h, i as j; del j\n__all__ += ['x']\n";
    for end in 0..source.len() {
        lint("a.py", &source[..end]);
        lint("a.py", &source[end..]);
    }
}

#[test]
fn deep_or_repetitive_brace_languages_take_linear_time_and_no_stack() {
    let many = 100_000;
    for source in [
        "(".repeat(many) + &")".repeat(many),
        "{".repeat(many),
        "fn a ".repeat(many),
        "return ".repeat(many),
        "{return a ".repeat(many) + &"}".repeat(many),
        "if (a) {".repeat(many) + &"}".repeat(many),
        "if (a) {} else {".repeat(many) + &"}".repeat(many),
        "if (a) {} else ".repeat(many),
        "switch (a) { case b: ".repeat(many) + &"}".repeat(many),
        format!("switch (a) {{ {} }}", "case b: ".repeat(many)),
        "let a = ".repeat(many),
        "let a = 1; ".repeat(many),
        "[a] = ".repeat(many),
        "[".repeat(many) + "a" + &"] = 1".repeat(many),
        "vsprintf(".repeat(many) + &")".repeat(many),
        "a ? true : false ".repeat(many),
        "import { a } from ".repeat(many),
        "if (a.".repeat(many),
    ] {
        for path in ["a.ts", "a.rs", "a.c", "a.hpp"] {
            finishes(path, &source);
        }
    }
}

#[test]
fn every_prefix_of_a_brace_language_file_is_read_without_failing() {
    let source = "import a, { b as c } from 'd';\n#if X\nfn f(a: b) -> c { let x = y ? true : false; if (a = b) { if (c) {} } else { if d {} } return a; }\nswitch (a) { case b::c: break; default: goto e; }\nA { a: a }; memset(a, 1, 0); catch (std::error e) {} a.filter(b).next(); a.nth(0); format!(\"\"); typeof a == 'b'; new Promise(async () => 1); [a, b] = c; var x;\nusing namespace a;\nstruct a { int b; };\n";
    for end in 0..source.len() {
        for path in ["a.ts", "a.rs", "a.c", "a.hpp"] {
            lint(path, &source[..end]);
            lint(path, &source[end..]);
        }
    }
}
