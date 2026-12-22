#![allow(clippy::unwrap_used)]

mod common;

use std::{path::Path, time::Instant};

use common::{format, formats};
use xfmt_format::Formatter;
use xfmt_syntax::for_path;

#[test]
fn comments_keep_their_order_and_place() {
    formats(
        "x = [  # one\n  1, # two\n  # three\n  2 # four\n  # five\n]  # six",
        "x = [  # one\n    1,  # two\n    # three\n    2,  # four\n    # five\n]  # six\n",
    );
    formats(
        "if a: # one\n    pass\n    # two\n  # three\n# four\nelse:\n    pass",
        "if a:  # one\n    pass\n    # two\n# three\n# four\nelse:\n    pass\n",
    );
    formats(
        "#no space\n#!not first\n#:special",
        "# no space\n#!not first\n#:special\n",
    );
}

#[test]
fn switched_off_code_is_kept_byte_for_byte() {
    formats(
        "x  = 1\n# fmt: off\ny  =  [1,\n  2]\n# fmt: on\nz  = 1\nw  =  1 # fmt: skip\n",
        "x = 1\n# fmt: off\ny  =  [1,\n  2]\n# fmt: on\nz = 1\nw  =  1  # fmt: skip\n",
    );
}

#[test]
fn spaces_that_a_reader_can_see_are_kept() {
    for source in [
        "x = f\"{a = }\"\n",
        "x = f\"{a: >10}\"\n",
        "x = \"\"\"a  \n  b\t\n\"\"\"\n",
        "x = f\"\"\"{a}  \n\"\"\"\n",
    ] {
        formats(source, source);
    }
}

#[test]
fn windows_line_endings_become_unix_ones_and_a_byte_order_mark_stays() {
    formats("\u{feff}x  = 1\r\ny = 2\r\n", "\u{feff}x = 1\ny = 2\n");
}

#[test]
fn code_that_is_not_understood_is_refused() {
    for source in [
        "x = (1",
        "x = 1)",
        "x = (1]",
        "x = 'a",
        "x = 'a\n'",
        "x = \"\"\"a",
        "x = 1 2",
        "if a:\n",
        "if a:\npass",
        "if a:\n        b\n    c",
        "x = $",
        "x = a \\ b",
        "case a:\n    pass",
        "for x",
        "x = 1\ry = 2",
        "x = f\"\"\"{\n    y  # why\n}\"\"\"",
    ] {
        assert!(
            format(source).is_err(),
            "{source:?} gave {:?}",
            format(source)
        );
    }
}

#[test]
fn a_refusal_points_at_the_problem() {
    let error = format("x = 1\ny = (2]\n").unwrap_err();
    assert_eq!(error.offset, 12);
    assert_eq!(
        error.to_string(),
        "this bracket closes a different kind of bracket"
    );
}

#[test]
fn only_languages_with_layout_rules_have_a_formatter() {
    let syntax = |file: &str| for_path(Path::new(file)).unwrap().1;
    assert!(Formatter::new(syntax("a.py")).is_some());
    assert!(Formatter::new(syntax("a.yaml")).is_none());
}

#[test]
fn hostile_input_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "(",
        "[",
        "{",
        ")",
        "f(",
        "x[",
        "f\"{",
        "'",
        "\"",
        "\"\"\"",
        "'\\",
        "\\",
        "#",
        "# a\n",
        "\n",
        ";",
        "a;",
        "not ",
        "-",
        "a+",
        "a if b else ",
        "lambda:",
        "a.b",
        "a.b()",
        "@",
        "a,",
        "(a),",
        "'a'",
        "'a'\n",
        "if a:",
        "if a:\n ",
        "...",
        "a=",
        "a**",
        "*",
        "a:",
        "[a for b in c ",
        "# fmt: off\n",
        "\t",
        "def f(a",
        "0",
        "0x",
        "1e",
        ".",
        "f\"{a:{",
        "(\n",
        "(#\n",
        "a#\n",
        "(a #\n",
        "[#\n,",
    ];
    let start = Instant::now();
    for fragment in fragments {
        for wrapped in [
            fragment.repeat(20_000),
            format!("x = ({}", fragment.repeat(20_000)),
            format!("x = ({})", fragment.repeat(20_000)),
        ] {
            if let Ok(formatted) = format(&wrapped) {
                assert_eq!(format(&formatted).unwrap(), formatted, "{fragment:?}");
            }
        }
    }
    assert!(start.elapsed().as_secs() < 60, "took {:?}", start.elapsed());
}
