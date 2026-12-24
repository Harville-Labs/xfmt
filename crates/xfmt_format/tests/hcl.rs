#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.tf", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[test]
fn neighbouring_equals_signs_and_comments_line_up() {
    formats(
        "resource \"a\" \"b\" {\nc=1 # one\n    long_name   = 2    # two\n\n  d = 3\n}\n",
        "resource \"a\" \"b\" {\n  c         = 1 # one\n  long_name = 2 # two\n\n  d = 3\n}\n",
    );
    stays("a = 1\nbbb = {\n  c = 1\n}\ndd = 1\n");
    formats("é = 1\nab = 2\n", "é  = 1\nab = 2\n");
}

#[test]
fn operators_brackets_and_calls_take_one_form() {
    for (source, expected) in [
        ("a?-b:c", "a ? -b : c"),
        ("a -1", "a - 1"),
        ("! a&&b", "!a && b"),
        ("[ 1,2 , 3 ]", "[1, 2, 3]"),
        ("{a=1,b = 2}", "{ a = 1, b = 2 }"),
        ("{  }", "{}"),
        ("f (1 ,b ...)", "f(1, b...)"),
        ("a [0] . b[ * ].*.c", "a[0].b[*].*.c"),
        ("[for x in [1]:x if x!=1]", "[for x in [1] : x if x != 1]"),
        (
            "{for k,v in a:k=>v...}",
            "{ for k, v in a : k => v... }",
        ),
        ("provider :: a::b( 1 )", "provider::a::b(1)"),
        (
            "\"é${ a+1 }%{ if b }c%{ endif }\"",
            "\"é${a + 1}%{if b}c%{endif}\"",
        ),
        (
            "\"$${ a+1 } %%{ x \\\" }\"",
            "\"$${ a+1 } %%{ x \\\" }\"",
        ),
        ("1.5e+3*2", "1.5e+3 * 2"),
    ] {
        formats(&format!("x = {source}\n"), &format!("x = {expected}\n"));
    }
}

#[test]
fn a_heredoc_keeps_its_text() {
    formats(
        "a {\nb = <<-EOF\n  x   ${ c+1 }  \n   EOF not yet\n     EOF\nd   = 1\n}\n",
        "a {\n  b = <<-EOF\n  x   ${c + 1}  \n   EOF not yet\n     EOF\n  d = 1\n}\n",
    );
    stays("a = f(<<A\nx\nA\n  , <<B\n  B\n)\n");
}

#[test]
fn spellings_from_before_terraform_0_12_are_replaced() {
    formats("a = \"${var.b}\"\n", "a = var.b\n");
    formats("a = \"${f(\"${b}\")}\"\n", "a = f(\"${b}\")\n");
    stays("a = \"${b}${c}\"\nd = [\"${b}\"]\n");
    formats("a = \"${b ?\n1 : 2}\"\n", "a = (b ?\n1 : 2)\n");
    formats("a = \"${(b) +\n(c)}\"\n", "a = ((b) +\n(c))\n");
    formats(
        "variable a {\n  type = \"list\"\n}\n",
        "variable \"a\" {\n  type = list(string)\n}\n",
    );
    formats(
        "variable \"a\" {\n  type = map\n}\n",
        "variable \"a\" {\n  type = map(any)\n}\n",
    );
    stays("resource \"a\" \"b\" {\n  type = \"string\"\n}\n");
}

#[test]
fn only_terraform_gets_newer_spellings() {
    let source = "target \"a\" {\n  tags = \"${b}\"\n}\ngroup c {\n}\n";
    file_formats("docker-bake.hcl", source, source);
    file_formats("a.tfvars", "a = \"${b}\"\n", "a = b\n");
    file_formats("a.tftest.hcl", "a = \"${b}\"\n", "a = b\n");
}

#[test]
fn comments_and_blank_lines_keep_their_place() {
    formats(
        "\n\n# a  \na {\n// b\n\n\n  /* c\n   d */\n  e = [ # f\n1, /* g */ 2\n]\n}\n\n\n",
        "# a\na {\n  // b\n\n\n  /* c\n   d */\n  e = [ # f\n    1, /* g */ 2\n  ]\n}\n",
    );
    formats("a = 1 # b", "a = 1 # b\n");
    formats("a {\r\nb = 1\r\n}\r\n", "a {\n  b = 1\n}\n");
    formats("", "");
}

#[test]
fn a_file_that_is_not_understood_is_refused() {
    for source in [
        "a",
        "a = ",
        "a = 1 2",
        "a = [1 2]",
        "a = {b 1}",
        "a = f(1",
        "a = \"b",
        "a = \"${b\"",
        "a = <<EOF\nb",
        "a = <<\nb",
        "a {",
        "a }",
        "a = b.",
        "a = 'b'",
        "a = 1 /* b",
        "a \"${b}\" {}",
        "a = b::c",
        "a = b ? c",
        "= 1",
        "a = 1\rb = 2",
    ] {
        assert!(format_file("a.tf", source).is_err(), "{source:?}");
    }
}

#[test]
fn hostile_input_takes_linear_time_and_bounded_stack() {
    let deep = 100_000;
    let sources = [
        format!("a = {}", "[".repeat(deep)),
        format!("a = {}", "{a=".repeat(deep)),
        format!("a = {}", "\"${".repeat(deep)),
        format!("a = {}1", "-".repeat(deep)),
        format!("a = b{}", "[0].c".repeat(deep)),
        format!("a = \"{}\"", "${a}$$".repeat(deep)),
        format!("a = <<A\n{}\nA\n", "${a}%".repeat(deep)),
        format!("a = <<A\n{}", "B\n".repeat(deep)),
        "a {\n".repeat(deep),
        "a = 1 # b\n".repeat(deep),
        "a = \"${a}\"\n".repeat(deep),
        "/*".repeat(deep),
        format!("a = {}1", "1+".repeat(deep)),
        format!("a = {}1", "a?".repeat(deep)),
    ];
    for source in sources {
        let start = Instant::now();
        let _ = format_file("a.tf", &source);
        let shown = &source[..12];
        assert!(start.elapsed().as_secs() < 5, "{shown} took too long");
    }
}
