#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::format_file;

const SMALL: usize = 4_000;
const FACTOR: usize = 8;

/// Hostile input, as a start, a part that repeats and an end.
const SHAPES: [(&str, &str, &str); 24] = [
    ("int x = ", "a+", "a;"),
    ("x = ", "f()", ";"),
    ("x = f", "[1]", ";"),
    ("x = f", "(1)", ";"),
    ("x = a", ".b(c)", ";"),
    ("x = a", " ? b : c", ";"),
    ("x = ", "a<", "a;"),
    ("x = ", "a<b>", "a;"),
    ("x = ", "a = ", "a;"),
    ("x = {", "{1},", "};"),
    ("x = {", "[1] = 2,", "};"),
    ("", ";", ""),
    ("", "{}", ""),
    ("", "/**/", ""),
    ("x", "/*\n*/", ";"),
    ("", "// a\n", ""),
    ("x = {", "1, // a\n", "};"),
    ("", "#if 0\n#else\n", "\n"),
    ("", "#if A\n}\n#endif\n", "\n"),
    ("", "// clang-format off\n", ""),
    ("", "MACRO(a)\n", ""),
    ("", "template <class T> ", "x;"),
    ("x = ", "\"a\" ", ";"),
    ("x = ", "* & - ", "a;"),
];

fn seconds(source: &str) -> f64 {
    let run = || {
        let start = Instant::now();
        let _ = format_file("a.cc", source);
        start.elapsed().as_secs_f64()
    };
    (0..5).map(|_| run()).fold(f64::INFINITY, f64::min)
}

#[test]
fn time_grows_with_the_length_of_the_file_whatever_it_holds() {
    for (start, part, end) in SHAPES {
        let source = |count: usize| format!("{start}{}{end}\n", part.repeat(count));
        let (small, large) = (seconds(&source(SMALL)), seconds(&source(SMALL * FACTOR)));
        let limit = 4.0 * FACTOR as f64 * small + 0.01;
        assert!(large < limit, "{part:?} took {small} s, then {large} s");
    }
}

#[test]
fn deep_nesting_is_refused_before_the_stack_runs_out() {
    for (open, close) in [
        ("(", ")"),
        ("[", "]"),
        ("{", "}"),
        ("({", ";})"),
        ("if (a) ", ""),
    ] {
        for depth in [90, 150, 100_000] {
            let source = format!("x = {}1{};", open.repeat(depth), close.repeat(depth));
            let result = format_file("a.cc", &source);
            assert!(result.is_ok() || depth > 90, "{open:?} nested {depth} deep");
        }
        let unclosed = format!("void f() {{ {}", open.repeat(100_000));
        assert!(format_file("a.cc", &unclosed).is_err(), "{open:?}");
    }
}

#[test]
fn unfinished_input_is_refused_without_crashing() {
    let source = "#if A\nint f(T *a) { return a[\"b\"] ? 'c' : d<e>(1); /* g */ }\n#endif // h\n";
    for end in 0..source.len() {
        let _ = format_file("a.cc", &source[..end]);
        let _ = format_file("a.cc", &source[end..]);
        let _ = format_file("a.c", &source[end..]);
    }
}

#[test]
fn a_lone_separator_before_comments_does_not_overflow_the_stack() {
    let words = "word ".repeat(20);
    let source = format!("struct a {{\n}};,// {words}\n// pointers.\n");
    let _ = format_file("a.cc", &source);
}

#[test]
fn directives_inside_an_unfinished_enum_are_no_crash() {
    let source = "enum a {\n#ifndef B\nenum c {\n  D = #if B\n#else\n#endif\n};\n";
    let _ = format_file("a.cc", source);
}

#[test]
fn a_file_may_start_with_any_operator() {
    let long = "a".repeat(120);
    for operator in [
        "=", "/=", ":", "::", "?", ",", ";", ".", "->", "<", ">", "&&", "*", "#", "\\",
    ] {
        for file in ["a.c", "a.cc"] {
            let _ = format_file(file, &format!("{operator}{long} = {long}"));
            let _ = format_file(file, &format!("{operator}{}", "==".repeat(50)));
            let _ = format_file(
                file,
                &format!("{operator}{operator} {long}({long}) : {long}"),
            );
        }
    }
}
