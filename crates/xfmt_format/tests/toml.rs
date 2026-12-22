#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.toml", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[test]
fn keys_values_and_tables_take_one_form() {
    formats("a=1\n  b   =  [1,2 , ]", "a = 1\nb = [1, 2]\n");
    formats("a . \"b c\" .d=true", "a.\"b c\".d = true\n");
    formats(
        "x = {a=1,b  = {}, c = [ ]}",
        "x = { a = 1, b = {}, c = [] }\n",
    );
    formats("[ a . b ]  # c\n[[  d]]\n", "[a.b] # c\n[[d]]\n");
    formats("a = 1\r\nb = 2\r\n", "a = 1\nb = 2\n");
    formats("\n\na = 1\n\n\n\n\nb = 2\n\n", "a = 1\n\n\nb = 2\n");
    formats("", "");
}

#[test]
fn every_kind_of_value_is_kept_as_written() {
    stays(concat!(
        "a = 0x1F\nb = -1_000.5e+10\nc = +inf\nd = nan\ne = 0o755\nf = 1979-05-27 07:32:00Z\n",
        "g = 07:32:00.999\nh = 'C:\\path'\ni = \"\\\"#\"\nj = ''\n",
        "k = '''\n  a   # not a comment\n   b''''\nl = \"\"\"\\\n  x\\\"\"\"\"\"\"\n",
    ));
}

#[test]
fn an_array_breaks_when_it_is_long_or_broken_in_the_source() {
    formats("a = [\n1, 'x']", "a = [\n  1,\n  'x',\n]\n");
    stays("a = [\n  \"x\",\n]\n");
    formats("a = [\n]\n", "a = []\n");
    formats(
        "a = [\n\n  'x',\n\n\n  'y'\n\n]\n",
        "a = [\n  'x',\n\n\n  'y',\n]\n",
    );
    let long = "x".repeat(60);
    formats(
        &format!("a = ['{long}', '{long}']"),
        &format!("a = [\n  '{long}',\n  '{long}',\n]\n"),
    );
    formats(
        &format!("a = {{ version = '1', features = ['{long}', 'b', 'cccccccccccccc'] }}"),
        &format!(
            "a = {{ version = '1', features = [\n  '{long}',\n  'b',\n  'cccccccccccccc',\n] }}\n"
        ),
    );
}

#[test]
fn a_long_comment_does_not_break_its_line() {
    let comment = "x".repeat(100);
    stays(&format!("a = [\"b\", \"c\"] # {comment}\n"));
}

#[test]
fn numbers_keep_their_rows() {
    formats(
        "a = [\n 1,0,  0,\n 0,1, 0\n]\n",
        "a = [\n  1, 0, 0,\n  0, 1, 0,\n]\n",
    );
    let numbers = "1000, ".repeat(40);
    let row = "1000, ".repeat(16);
    let (row, rest) = (row.trim_end(), "1000, ".repeat(8));
    formats(
        &format!("a = [{numbers}]"),
        &format!("a = [\n  {row}\n  {row}\n  {}\n]\n", rest.trim_end()),
    );
}

#[test]
fn equals_signs_lined_up_on_purpose_stay_lined_up() {
    formats(
        "width     = 1\nedition   = [1,2]\nx         = 3 # c\n\ny  = 1\n",
        "width   = 1\nedition = [1, 2]\nx       = 3 # c\n\ny = 1\n",
    );
    formats("a   = 1\nbcd = 2\nef  =3\n", "a   = 1\nbcd = 2\nef  = 3\n");
    formats("a   = 1\nbcd = 2\nef = 3\n", "a = 1\nbcd = 2\nef = 3\n");
}

#[test]
fn comments_on_neighbouring_lines_line_up() {
    formats(
        "a = 1 # one\nbbb = 2 # two\ncccccc = 3\nd = 4  # four\n",
        "a = 1   # one\nbbb = 2 # two\ncccccc = 3\nd = 4 # four\n",
    );
    formats(
        "a = [\n 'x', # one\n 'yyy' # two\n # three\n]\n",
        "a = [\n  'x',   # one\n  'yyy', # two\n  # three\n]\n",
    );
    let long = "x".repeat(92);
    stays(&format!("a = 1 # {long}\nbbb = 2 # c\n"));
}

#[test]
fn comments_keep_their_place() {
    formats(
        "#a\n\n#b  \nx = [ # c\n# d\n1 # e\n, 2, # f\n# g\n] # h\n  # i\n",
        "#a\n\n#b\nx = [ # c\n  # d\n  1, # e\n  2, # f\n  # g\n] # h\n# i\n",
    );
}

#[test]
fn a_file_that_is_not_understood_is_refused() {
    for source in [
        "a",
        "a = ",
        "a = 1 2",
        "a = [1 2]",
        "a = [1,,2]",
        "a = 'x",
        "a = \"\"\"x",
        "[a",
        "[[a]",
        "a = { b = 1",
        "a = { b = 1,\n c = 2 }",
        "a = [1\n# b\n# c\n, 2]",
        "a = 1\rb = 2",
        "é = 1",
    ] {
        assert!(format_file("a.toml", source).is_err(), "{source:?}");
    }
}

#[test]
fn hostile_input_takes_linear_time_and_bounded_stack() {
    let deep = 200_000;
    let sources = [
        format!("a = {}", "[".repeat(deep)),
        format!("a = {}{}", "[".repeat(deep), "]".repeat(deep)),
        format!("a = {}", "{a=".repeat(deep)),
        format!("a = {}1", "[1,".repeat(deep)),
        format!("a = \"{}", "\\\"".repeat(deep)),
        format!("a = \"\"\"{}", "\"\"\\".repeat(deep)),
        format!("a = [{}]", "'x' # c\n,".repeat(deep)),
        "a  = 1 # b\n".repeat(deep),
        format!("{} = 1", "a.".repeat(deep)),
        "'".repeat(deep),
    ];
    for source in sources {
        let start = Instant::now();
        let _ = format_file("a.toml", &source);
        let shown = &source[..12];
        assert!(start.elapsed().as_secs() < 5, "{shown} took too long");
    }
}
