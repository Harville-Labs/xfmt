#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.swift", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[track_caller]
fn refuses(source: &str, line: usize, reason: &str) {
    let error = format_file("a.swift", source).unwrap_err();
    let at = source[..error.offset].matches('\n').count() + 1;
    assert_eq!((at, error.reason.contains(reason)), (line, true), "{error}");
}

#[test]
fn comments_stay_where_they_are() {
    formats(
        r"import A// why
/// Docs.
///  More.
func f(/* none */) {// start
  // first

  /* block
     two */
  let x = a + // after
    b

  switch x {
  // before
  case 1:// one
    break
  }
  // end
}
// last
",
        r"import A  // why
/// Docs.
///  More.
func f(/* none */) {  // start
  // first

  /* block
     two */
  let x =
    a  // after
    + b

  switch x {
  // before
  case 1:  // one
    break
  }
  // end
}
// last
",
    );
}

#[test]
fn an_operator_with_several_comments_around_it_keeps_their_order() {
    formats(
        "x = a + /* one */\n// two\nb\n",
        "x =\n  a /* one */\n  // two\n  + b\n",
    );
}

#[test]
fn files_with_mistakes_are_left_alone() {
    refuses("let a = 1\nf(\n", 3, "doesn't expect this");
    refuses("let a = \"b\n", 1, "never closed");
    refuses("let a = 1\n/* b\n", 2, "never closed");
    refuses("let a = 1 let b = 2\n", 1, "doesn't expect this");
    refuses("struct A {\n", 2, "doesn't expect this");
}

#[test]
fn marked_code_stays_as_it_is() {
    stays("// swift-format-ignore\nlet matrix = [\n  1,0,\n  0,1]\nlet a = 1\n");
    stays("struct A {\n  // swift-format-ignore\n  var  a=1\n\n  var b = 1\n}\n");
    stays("// swift-format-ignore-file\nlet  a=1\n");
}

#[test]
fn line_breaks_that_end_a_statement_stay() {
    stays("let a = b\n(c)\n");
    stays("a\n  .b\n");
    stays("let a = b\n[1].forEach(f)\n");
}

#[test]
fn spaces_that_change_an_operator_stay() {
    stays("let a = b - c\nlet d = b\nlet e = -c\nlet f = b! + c\n");
    formats("let a = b   -   -c\n", "let a = b - -c\n");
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
        "&",
        "- ",
        "a+",
        "a*b+",
        "{ a in ",
        "if x {",
        "x:",
        "switch x { case y:",
        "struct a {",
        "a<",
        "<",
        "/**/",
        "//\n",
        "x,",
        "/* a */ ",
        "\n",
        "`",
        "\"",
        "\"\"\"\n",
        "#\"",
        "\"\\(",
        ";",
        "x\n",
        "!(",
        "//a\n\n",
        "x /*a*/ ",
        "...",
        "case ",
        "#if a\n",
        "#else\n",
        "@a ",
        "@a(",
        "a ? b : ",
        "try ",
        "a as ",
        "\\.",
        "/",
        "let a = ",
        "func a(",
        "get {",
        "#a(",
        "a = ",
        "some ",
        "->",
        "A & ",
    ];
    let starts = ["", "let x = ", "let x: ", "func f() {\n", "struct A {\n"];
    for start in starts {
        for fragment in fragments {
            for end in ["", "}\n", ")\n"] {
                let source = start.to_owned() + &fragment.repeat(10_000) + end;
                let begin = Instant::now();
                let _ = format_file("a.swift", &source);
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
        ("let x = ", "(", "1", ")"),
        ("let x = ", "f(", "1", ")"),
        ("let x = ", "[", "1", "]"),
        ("let x = ", "{ ", "1", " }"),
        ("let x: ", "[", "Int", "]"),
        ("let x: ", "A<", "Int", ">"),
        ("", "if x {\n", "f()", "\n}"),
        ("", "if x {\n} else ", "{\n}", ""),
        ("", "switch x {\ncase y:\n", "f()", "\n}"),
        ("", "struct A {\n", "", "\n}"),
        ("", "#if a\n", "f()", "\n#endif"),
        ("", "f { ", "1", " }"),
    ];
    for (start, open, middle, close) in nested {
        for depth in [60, 100, 149, 150, 151, 5_000] {
            let source = format!(
                "{start}{}{middle}{}\n",
                open.repeat(depth),
                close.repeat(depth)
            );
            if let Ok(text) = format_file("a.swift", &source) {
                assert_eq!(format_file("a.swift", &text).unwrap(), text);
            }
        }
    }
}
