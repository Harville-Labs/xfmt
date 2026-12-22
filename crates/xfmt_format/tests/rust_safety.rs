#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::format_file;

fn format(source: &str) -> Result<String, xfmt_format::Unformattable> {
    format_file("a.rs", source)
}

#[test]
fn code_that_is_not_understood_is_refused() {
    for source in [
        "fn a() {",
        "fn a() }",
        "fn a(]",
        "let a = 1;",
        "fn a() { b c }",
        "fn a() { \"b }",
        "fn a() { r#\"b\" }",
        "/* a",
        "struct",
        "fn a() { 1 .. 2 .. 3 }",
        "use a::{b;",
        "\u{1}",
    ] {
        let formatted = format(source);
        assert!(formatted.is_err(), "{source:?} gave {formatted:?}");
    }
}

#[test]
fn hostile_input_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "(",
        "[",
        "{",
        ")",
        "}",
        "a(",
        "a[",
        "a{",
        "a!(",
        "a![",
        "a!{",
        "\"",
        "'",
        "'a ",
        "r#",
        "/*",
        "//",
        "///a\n",
        "//a\n",
        "/**/",
        "\n",
        ";",
        "a;",
        "a::",
        "a::<",
        "a<",
        "<",
        ">",
        "&",
        "*",
        "-",
        "!",
        "a+",
        "a.b",
        "a.b()",
        "a?",
        "a,",
        "(a),",
        "|a|",
        "||",
        "|",
        "if a {",
        "if a {} else ",
        "match a {",
        "a=>",
        "a=>{",
        "a=>b,",
        "#[a]",
        "#![a]",
        "#",
        "$",
        "$(",
        "..",
        "a..",
        "a=",
        "a as ",
        "&'a ",
        "fn a(",
        "fn a() {",
        "fn a() {}",
        "mod a {",
        "mod a;",
        "use a::{",
        "use a;",
        "impl ",
        "impl a {",
        "where ",
        "dyn ",
        "for<",
        "fn(",
        "->",
        "move ||",
        "return ",
        "unsafe {",
        "let a = ",
        "a: ",
        "m!(a, ",
        "a.b(|| ",
        "[a; ",
        "struct a {",
        "enum a {",
        "macro_rules! a {",
        "0",
        "1.",
        "1e",
        "vec![",
        "assert!(a, \"\", ",
        "a(a, ",
        "a{a:",
        "(a, b)",
        "a.b(c).d(|e| ",
        "\"a\\\n",
    ];
    let start = Instant::now();
    for fragment in fragments {
        let many = fragment.repeat(10_000);
        for source in [
            many.clone(),
            format!("fn a() {{ {many} }}"),
            format!("fn a() {{ {}", fragment.repeat(120)),
            format!("fn a() {{ m!({many}); }}"),
        ] {
            let began = Instant::now();
            if let Ok(formatted) = format(&source) {
                assert_eq!(format(&formatted).unwrap(), formatted, "{fragment:?}");
            }
            let spent = began.elapsed();
            assert!(
                spent < Duration::from_secs(10),
                "{fragment:?} took {spent:?}"
            );
        }
    }
    assert!(
        start.elapsed().as_secs() < 120,
        "took {:?}",
        start.elapsed()
    );
}

#[test]
fn an_expression_of_any_length_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "()",
        "[0]",
        "?",
        ".b",
        ".b()",
        ".b(|| {})",
        " as b",
        " = a",
        " + a",
        " && a",
        " - a + a",
        " < a",
        "..a",
        "::b",
        ".0",
        " += a",
        "; a",
        " + (a)",
        "::<b>::c",
        ".b[0]",
        ".b()?",
        " || a && b",
        " {} else if a",
        ".await",
    ];
    for fragment in fragments {
        let source = format!("fn a() {{ a{}; }}", fragment.repeat(10_000));
        let began = Instant::now();
        if let Ok(formatted) = format(&source) {
            assert_eq!(format(&formatted).unwrap(), formatted, "{fragment:?}");
        }
        let spent = began.elapsed();
        assert!(
            spent < Duration::from_secs(10),
            "{fragment:?} took {spent:?}"
        );
    }
}

#[test]
fn code_nested_as_deep_as_allowed_ends_soon() {
    for (open, close) in [
        ("(", ")"),
        ("a(b, ", ")"),
        ("a.b(|| ", ")"),
        ("[a, ", "]"),
        ("{ ", " }"),
        ("if a { b } else ", ""),
        ("match a { b => ", ", }"),
        ("A { b: ", " }"),
        ("|| ", ""),
        ("m!(a, ", ")"),
        ("a + (", ")"),
        ("a[b.c + ", "]"),
    ] {
        for depth in [10, 20, 40, 70, 100, 150] {
            let source = format!(
                "fn a() {{ {}{{}}{} }}",
                open.repeat(depth),
                close.repeat(depth)
            );
            let began = Instant::now();
            if let Ok(formatted) = format(&source) {
                assert_eq!(format(&formatted).unwrap(), formatted, "{open:?}");
            }
            let spent = began.elapsed();
            assert!(
                spent < Duration::from_secs(5),
                "{open:?} {depth} took {spent:?}"
            );
        }
    }
}
