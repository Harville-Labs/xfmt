#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

/// The expected texts are what gofmt writes.
#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.go", source, expected);
}

#[track_caller]
fn refuses(source: &str, line: usize, reason: &str) {
    let error = format_file("a.go", source).unwrap_err();
    let at = source[..error.offset].matches('\n').count() + 1;
    assert_eq!((at, error.reason.contains(reason)), (line, true), "{error}");
}

#[test]
fn files_with_mistakes_are_left_alone() {
    refuses(
        "package a\n\nfunc f() {\n\tg(\n}\n",
        5,
        "a value is missing",
    );
    refuses("package a\n\nvar x = \"b\n", 3, "never closed");
    refuses("func f() {}\n", 1, "starts with `package`");
    refuses(
        "package a\n\nvar x int\n\nimport \"b\"\n",
        5,
        "imports have to come first",
    );
    refuses("package a\n\nvar x = 089\n", 3, "not valid Go");
}

/// gofmt itself needs two rounds for the first, since `f` looks short only on its last line.
#[test]
fn a_second_run_changes_nothing() {
    formats(
        "package a\n\nfunc f[T interface{\nm()\n}]() {}\n",
        "package a\n\nfunc f[T interface {\n\tm()\n}]() {\n}\n",
    );
}

#[test]
fn hostile_input_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "(",
        "[",
        "{",
        "}",
        "x.",
        "x(",
        "[]",
        "*",
        "<-",
        "- ",
        "a+",
        "a*b+",
        "func(",
        "func(){",
        "if x {",
        "x:",
        "switch{case x:",
        "struct{a ",
        "map[",
        "chan ",
        "/**/",
        "//\n",
        "x,",
        "/* a */ ",
        "T{",
        "T{a:",
        "a[b:",
        "\n",
        "`",
        "\"",
        ";",
        "x\n",
        "!(",
        "//a\n\n",
        "&T{{",
        "x /*a*/ ",
        "[...]",
        "interface{",
        "case ",
        "\"a\"\n",
    ];
    let starts = [
        "",
        "package a\n",
        "package a\nvar x = ",
        "package a\nfunc f() {\n",
    ];
    let more = [
        "package a\nimport (\n",
        "package a\ntype T[",
        "package a\nconst (\n",
    ];
    for start in starts.into_iter().chain(more) {
        for fragment in fragments {
            for end in ["", "}\n", ")\n"] {
                let source = start.to_owned() + &fragment.repeat(20_000) + end;
                let begin = Instant::now();
                let _ = format_file("a.go", &source);
                let time = begin.elapsed();
                assert!(
                    time < Duration::from_secs(5),
                    "{start:?} {fragment:?}: {time:?}"
                );
            }
        }
    }
}

#[test]
fn code_that_is_nested_as_deeply_as_allowed_fits_on_the_stack() {
    let nested = [
        ("x = ", "(", "1", ")"),
        ("x = ", "f(", "1", ")"),
        ("x = ", "[]T{", "1", "}"),
        ("x = ", "T{{\na: ", "1", ",\n}}"),
        ("x = ", "a", "", ".f(1)"),
        ("x = a", "", "", ".b"),
        ("x = a", "", "", " + b*c"),
        ("x = ", "a*(b + ", "1", ")"),
        ("x = ", "- ", "1", ""),
        ("x = ", "func() int { return ", "1", " }"),
        ("x = ", "func() {\n", "f()", "\n}"),
        ("", "if x {\n", "f()", "\n}"),
        ("", "if x {\n} else ", "{\n}", ""),
        ("", "switch {\ncase x:\n", "f()", "\n}"),
        ("var x ", "struct{ a ", "int", " }"),
        ("var x ", "func(a ", "int", ")"),
        ("var x ", "map[string]", "int", ""),
        ("", "a:\n", "f()", ""),
    ];
    for (start, open, inside, close) in nested {
        for count in [100, 295, 299, 590, 1190] {
            let (open, close) = (open.repeat(count), close.repeat(count));
            let source = format!("package a\n\nfunc f() {{\n\t{start}{open}{inside}{close}\n}}\n");
            let result = format_file("a.go", &source);
            assert!(result.is_ok() || count > 100, "{open:.20}: {result:?}");
        }
    }
}
