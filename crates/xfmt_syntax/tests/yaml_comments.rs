#![allow(clippy::unwrap_used)]

use std::{
    path::Path,
    time::{Duration, Instant},
};

use xfmt_syntax::{Kind, Scanner, for_path};

fn comments(path: &str, source: &str) -> Vec<String> {
    let mut found = Vec::new();
    Scanner::new(for_path(Path::new(path)).unwrap().1).scan(source.as_bytes(), |span| {
        if span.kind != Kind::String {
            found.push(source[span.start..span.end].to_owned());
        }
    });
    found
}

#[test]
fn a_hash_in_quotes_or_in_a_word_starts_no_comment() {
    for source in [
        "a: \"b # c\"\n",
        "a: 'it''s # c'\n",
        "a: \"b \\\" # c\"\n",
        "a: \"b\n  # c\"\n",
        "a: [\"b # c\", 'd # e']\n",
        "a: b#c\n",
        "\"a # b\": c\n",
        "- !tag \"a # b\"\n",
    ] {
        assert_eq!(comments("a.yaml", source), [""; 0], "{source}");
        let after = format!("{source}d: 1 # real\n");
        assert_eq!(comments("a.yaml", &after), ["# real"], "{after}");
    }
}

#[test]
fn a_block_of_text_has_no_comments() {
    for source in [
        "a: |\n  # Heading\n\n  issue #1 # c\n",
        "a: >-\n  # b\n",
        "a:\n  - |2\n    # b\n",
        "a:\n- b: |\n    # b\n  c: d\n",
        "a:\n  |\n  # b\n",
        "a: &b !c |\n  # b\n",
    ] {
        assert_eq!(comments("a.yaml", source), [""; 0], "{source}");
        let after = format!("{source}d: 1 # real\n");
        assert_eq!(comments("a.yaml", &after), ["# real"], "{after}");
    }
    assert_eq!(
        comments("a.yaml", "a: | # b\n  # c\n# d\ne: 1\n"),
        ["# b", "# d"]
    );
    assert_eq!(comments("a.yaml", "--- |\n# a\n---\n# b\n"), ["# b"]);
}

#[test]
fn quotes_inside_a_word_hide_no_comment() {
    assert_eq!(
        comments("a.yaml", "a: it's # b\nc: \"d\" # e\n"),
        ["# b", "# e"]
    );
    assert_eq!(comments("a.yaml", "a: 5\" # b\n"), ["# b"]);
    assert_eq!(
        comments("a.yaml", "a: [b, c] # d\ne: {f: g} # h\n"),
        ["# d", "# h"]
    );
    assert_eq!(comments("a.yaml", "a: \"b # c\nd: 1 # e\n"), ["# c", "# e"]);
}

#[test]
fn a_heredoc_in_terraform_has_no_comments() {
    let source = "a = <<-EOF\n  # b\n  echo // c\n  EOF\nd = 1 # e\nf = 1 << 2 // g\n";
    assert_eq!(comments("a.tf", source), ["# e", "// g"]);
}

#[test]
fn hostile_yaml_takes_linear_time() {
    for text in [
        "\"",
        "- '",
        "[",
        "a: |\n",
        "'' ",
        "- \"\\\" ",
        "a: \"\n",
        "#a",
        "a:b",
        "- ",
    ] {
        let started = Instant::now();
        comments("a.yaml", &text.repeat(300_000));
        assert!(started.elapsed() < Duration::from_secs(5), "{text}");
    }
    let started = Instant::now();
    comments("a.tf", &"a = <<E\n".repeat(200_000));
    assert!(started.elapsed() < Duration::from_secs(5));
}
