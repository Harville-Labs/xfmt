use std::time::{Duration, Instant};

use crate::support::lint;

const LIMIT: Duration = Duration::from_secs(5);

fn finishes(path: &str, source: &str) {
    let start = Instant::now();
    lint(path, source);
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
