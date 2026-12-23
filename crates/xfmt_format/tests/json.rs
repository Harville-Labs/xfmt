#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.json", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[test]
fn brackets_that_fit_stay_on_one_line() {
    formats(
        "{\"a\":1,\"b\" : [1,2 ],\"c\":{ },\"d\":[\n]}",
        "{ \"a\": 1, \"b\": [1, 2], \"c\": {}, \"d\": [] }\n",
    );
    formats(
        "[{\"a\":1,\"b\":2},{\"a\":1,\"b\":2}]",
        "[{ \"a\": 1, \"b\": 2 }, { \"a\": 1, \"b\": 2 }]\n",
    );
    formats(" \"text\" ", "\"text\"\n");
    formats("\u{feff}{}", "\u{feff}{}\n");
}

#[test]
fn brackets_that_are_long_or_broken_in_the_source_take_several_lines() {
    formats(
        "{\n\"a\":[{\"b\":1}, 2], \"c\": [\n1]}",
        "{\n  \"a\": [{ \"b\": 1 }, 2],\n  \"c\": [\n    1\n  ]\n}\n",
    );
    let long = "x".repeat(60);
    formats(
        &format!("{{\n\"a\": [\"{long}\", \"{long}\"]}}"),
        &format!("{{\n  \"a\": [\n    \"{long}\",\n    \"{long}\"\n  ]\n}}\n"),
    );
}

#[test]
fn what_other_programs_write_with_an_indent_of_two_is_formatted() {
    stays(concat!(
        "{\n  \"name\": \"x\",\n  \"files\": [\n    \"dist\"\n  ],\n  \"empty\": {},\n",
        "  \"sizes\": [\n    1,\n    2,\n    3\n  ],\n  \"none\": []\n}\n",
    ));
}

#[test]
fn a_line_is_full_after_100_columns() {
    let text = "x".repeat(91);
    let fits = format!("[\"{text}\", 12]\n");
    assert_eq!(fits.len(), 100);
    stays(&fits);
    let wide = format!("{{\n  \"a\": [\"{}\", 1]\n}}\n", "x".repeat(86));
    stays(&wide);
    formats(
        &wide.replace("]\n}", "],\"b\":1\n}"),
        &format!(
            "{{\n  \"a\": [\n    \"{}\",\n    1\n  ],\n  \"b\": 1\n}}\n",
            "x".repeat(86)
        ),
    );
}

#[test]
fn numbers_keep_their_rows() {
    stays("[\n  1, 0, 0,\n  0, 1, 0\n]\n");
    let row = "1000, ".repeat(16);
    formats(
        &format!("{{\n\"a\": [{}1]}}", "1000, ".repeat(16)),
        &format!("{{\n  \"a\": [\n    {}\n    1\n  ]\n}}\n", row.trim_end()),
    );
}

#[test]
fn values_keys_and_repeats_are_kept_as_written() {
    stays(
        "{\n  \"b\": 1e-09,\n  \"a\": 1.0,\n  \"b\": -0,\n  \"\\u0061\": \"\\/\\u00e9 // no\"\n}\n",
    );
}

#[test]
fn blank_lines_between_items_stay() {
    formats(
        "{\n\n\"a\": 1,\n\n\n\"b\": 2,\n\"c\": 3\n\n}\n\n",
        "{\n  \"a\": 1,\n\n  \"b\": 2,\n  \"c\": 3\n}\n",
    );
}

#[test]
fn a_comma_after_the_last_item_goes() {
    formats("{\n\"a\": [1,],\n}", "{\n  \"a\": [1]\n}\n");
    file_formats(
        "tsconfig.json",
        "{\"a\": [\n1, // b\n],}",
        "{\n  \"a\": [\n    1 // b\n  ]\n}\n",
    );
}

#[test]
fn comments_keep_their_place() {
    formats(
        "// a\n\n/* b */ {// c\n\"d\": 1 // e\n, \"f\": 2, /* g */ \"h\": 3, // i\n\n  // j\n} // k\n// l",
        concat!(
            "// a\n\n/* b */ {\n  // c\n  \"d\": 1, // e\n  \"f\": 2,\n  /* g */ \"h\": 3 // i\n\n",
            "  // j\n} // k\n// l\n",
        ),
    );
    stays("{\n  \"a\": 1 /* b */,\n  \"c\": 2, /* d */\n  \"e\": 3\n}\n");
    formats("{ /* a */ }", "{\n  /* a */\n}\n");
    formats(
        "{\n/**\n * a\n */\n\"b\": 1}",
        "{\n  /**\n   * a\n   */\n  \"b\": 1\n}\n",
    );
}

#[test]
fn a_package_manifest_has_one_value_on_each_line() {
    file_formats(
        "package.json",
        "{\"files\":[\"a\",\"b\"],\"c\":{},\n\n\"d\":[1,2]}",
        "{\n  \"files\": [\n    \"a\",\n    \"b\"\n  ],\n  \"c\": {},\n\n  \"d\": [\n    1,\n    2\n  ]\n}\n",
    );
}

#[test]
fn one_long_line_from_a_program_stays() {
    stays(&format!("{{\"a\":[{}1]}}", "1,".repeat(60)));
    stays("");
}

#[test]
fn json5_keeps_its_own_notation() {
    file_formats(
        "a.json5",
        "{\nunquoted:'it\\'s', $a_1 : +0x1F, b: .5, c: 5., d: -Infinity, e: NaN, 'f': \"g\",}",
        concat!(
            "{\n  unquoted: 'it\\'s',\n  $a_1: +0x1F,\n  b: .5,\n  c: 5.,\n  d: -Infinity,\n",
            "  e: NaN,\n  'f': \"g\"\n}\n",
        ),
    );
}

#[test]
fn windows_line_endings_become_unix_ones() {
    formats("{\r\n\"a\": 1\r\n}\r\n", "{\n  \"a\": 1\n}\n");
}

#[test]
fn a_file_that_is_not_understood_is_refused() {
    for source in [
        "{\"a\" 1}",
        "{\"a\": }",
        "{\"a\": 1 \"b\": 2}",
        "[1,,2]",
        "[,1]",
        "{,}",
        "[1",
        "[1}",
        "[1]]",
        "{\"a\": 1}\n{\"a\": 1}",
        "{a: 1}",
        "{'a': 1}",
        "['a']",
        "[01]",
        "[1.]",
        "[.5]",
        "[+1]",
        "[1e]",
        "[NaN]",
        "[True]",
        "\"a",
        "\"a\nb\"",
        "// a",
        "[1] /* a",
        "[1 / 2]",
        "[1 # a\n]",
        "{\"a\": // b\n1}",
        "{\"a\" /* b */: 1}",
        "[1]\r[2]",
    ] {
        assert!(format_file("a.json", source).is_err(), "{source:?}");
    }
}

#[test]
fn a_file_with_placeholders_is_a_template() {
    for source in [
        "{\"a\": {{ value }}}",
        "{\n{% if a %}\n\"a\": 1}",
        "{\"a\": <%= a %>}",
        "{\"a\": ${a}}",
    ] {
        let problem = format_file("a.json", source).unwrap_err();
        assert!(problem.is_intended(), "{source:?}");
    }
    let problem = format_file("a.json", "{\"a\": \"{{b}}\", c}").unwrap_err();
    assert!(!problem.is_intended());
}

#[test]
fn hostile_input_takes_linear_time_and_bounded_stack() {
    let many = 200_000;
    let sources = [
        "[".repeat(many),
        format!("{}{}", "[".repeat(many), "]".repeat(many)),
        format!("\n{}", "{\"a\":".repeat(many)),
        format!("[\n{}1]", "[1,".repeat(many)),
        format!("[\n\"{}", "\\\"".repeat(many)),
        format!("[\n{}1]", "1,".repeat(many)),
        format!("[\n{}1]", "1, // a\n".repeat(many)),
        format!("[\n{}1]", "/* a */ ".repeat(many)),
        format!("[\n1 {}, 2]", "/* a */ ".repeat(many)),
        format!("[\n{}1]", "[[[[[[1,1]]]]]],".repeat(many)),
        format!("[\n{}{}", "[".repeat(80), " ".repeat(many * 10)),
        format!("[\n{}\"{}\"", "[".repeat(80), "a".repeat(many * 10)),
        "/".repeat(many),
    ];
    for source in sources {
        let start = Instant::now();
        let _ = format_file("a.json", &source);
        let shown = &source[..12];
        assert!(start.elapsed().as_secs() < 5, "{shown} took too long");
    }
}
