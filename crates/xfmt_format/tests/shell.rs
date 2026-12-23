#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.sh", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[track_caller]
fn refuses(source: &str, line: usize, reason: &str) {
    let error = format_file("a.sh", source).unwrap_err();
    let at = source[..error.offset].matches('\n').count() + 1;
    assert_eq!((at, error.reason.contains(reason)), (line, true), "{error}");
}

#[test]
fn blocks_are_indented_by_two_spaces() {
    formats(
        "if a\nthen\n\tb\nelif c; then d\nelse\n        e\nfi\n",
        "if a; then\n  b\nelif c; then\n  d\nelse\n  e\nfi\n",
    );
    formats(
        "while a; do\n    b\ndone <c\nfor x in 1   2\ndo\n    d\ndone",
        "while a; do\n  b\ndone <c\nfor x in 1 2; do\n  d\ndone\n",
    );
    formats("f ()\n{\n    a\n}\n", "f() {\n  a\n}\n");
    formats("(\n    a\n)\n", "(\n  a\n)\n");
}

#[test]
fn case_branches_stay_at_the_level_of_the_case() {
    formats(
        "case $1 in\n    a|b ) c;;\n    (d)\n        e\n        f\n        ;;\n    *) ;;\nesac\n",
        "case $1 in\na | b) c ;;\nd)\n  e\n  f\n  ;;\n*) ;;\nesac\n",
    );
    formats(
        "case $1 in a) b;; *)\n c;; esac\n",
        "case $1 in\na) b ;;\n*)\n  c\n  ;;\nesac\n",
    );
}

#[test]
fn a_group_on_one_line_stays_there_if_it_fits() {
    stays("a || { b >&2; exit 1; }\n");
    stays("(cd a && b)\n");
    stays("x=$(cd a; pwd)\n");
    stays("case $1 in\n--b) c=$2; shift 2 ;;\nesac\n");
    let long = "x".repeat(90);
    formats(
        &format!("a || {{ {long}; exit 1; }}\n"),
        &format!("a || {{\n  {long}; exit 1\n}}\n"),
    );
}

#[test]
fn all_bodies_of_an_if_open_together() {
    formats(
        "if a; then b\nc; else d; fi\n",
        "if a; then\n  b\n  c\nelse\n  d\nfi\n",
    );
    stays("if a; then b; else c; fi\n");
}

#[test]
fn spaces_between_words_and_operators_are_even() {
    formats(
        "a   b>c  2> d&&e|f||  g &\n",
        "a b >c 2>d && e | f || g &\n",
    );
    formats("a;b\n", "a\nb\n");
    formats("x=$((a+b*2))\n", "x=$((a + b * 2))\n");
    formats("[[ a&&b ]]\n", "[[ a && b ]]\n");
    formats("a=( 1  2 )\n", "a=(1 2)\n");
}

#[test]
fn a_continued_command_keeps_its_lines() {
    formats("a b \\\n      c \\\n   d\n", "a b \\\n  c \\\n  d\n");
    formats("a \\\n  && b\n", "a &&\n  b\n");
    formats("a |\nb\n", "a |\n  b\n");
}

#[test]
fn text_that_a_layout_could_change_is_kept() {
    stays("cat <<A\n   $(  a;b  )\n\tc  \nA\n");
    formats(
        "if a; then\n\tcat <<-A\n\t\tb\n\tA\nfi\n",
        "if a; then\n  cat <<-A\n\t\tb\n\tA\nfi\n",
    );
    stays("a \"b   $(c   d;e)\n   f\" 'g   \n  h'\n");
    stays("[[ $a =~ ^(b  |c)$ ]]\n");
    stays("a${b:-c   d}\n");
    stays("a b\\\ncd e\n");
}

#[test]
fn backquotes_become_brackets_only_if_that_is_the_same() {
    formats("a=`b  c`\n", "a=$(b c)\n");
    stays("a=`b \\`c\\``\n");
    stays("a=`b \\\\$ c`\n");
    stays("a \"`b \\\"c\\\"`\"\n");
}

#[test]
fn comments_stay_next_to_the_same_code() {
    formats(
        "#!/bin/sh\n#a\nif b; then # c\n    # d\n    e   # f\n# g\nelse\n  h\nfi\n",
        "#!/bin/sh\n#a\nif b; then # c\n  # d\n  e # f\n# g\nelse\n  h\nfi\n",
    );
    formats("a # b\nccc # d\n", "a   # b\nccc # d\n");
}

#[test]
fn blank_lines_are_kept_between_commands_but_not_at_the_ends_of_blocks() {
    formats(
        "\n\na\n\n\n\nb\nif c; then\n\n  d\n\nfi\n\n",
        "a\n\nb\nif c; then\n  d\nfi\n",
    );
    formats("", "");
}

#[test]
fn double_brackets_in_sh_are_nested_subshells() {
    stays("#!/bin/sh\n((n=1+2))\n");
    formats("#!/bin/bash\n((n=1+2))\n", "#!/bin/bash\n((n = 1 + 2))\n");
}

#[test]
fn scripts_for_other_programs_and_templates_are_left_alone_on_purpose() {
    for source in [
        "#!/bin/zsh\na   b\n",
        "#!/usr/bin/env fish\na   b\n",
        "#!/usr/bin/env bats\n@test 'a' {\nb\n}\n",
        "#!/bin/sh\n'''exec' a \"$0\" \"$@\"\n' '''\nimport b\n",
        "a   b\n{{ if .c }}\nd\n{{ end }}\n",
    ] {
        let error = format_file("a.sh", source).unwrap_err();
        assert!(error.is_intended(), "{source}: {error}");
    }
}

#[test]
fn a_refusal_points_at_the_problem() {
    refuses("a\nb\r\n", 2, "carriage return");
    refuses("\n#!/bin/sh\na\n", 2, "`#!`");
    refuses("a\nfi\n", 2, "nothing to close");
    refuses("a\ncat <<B\nb\n", 3, "never ends");
    refuses("a\nb 'c\n", 2, "never closed");
    refuses("if a; then\n", 2, "");
    refuses("#!/bin/sh\nfunction a\n{\n  b\n}\n", 2, "Write `name() {`");
}

#[test]
fn hostile_input_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "(",
        "((",
        "$(",
        "$((",
        "${a:-",
        "`",
        "\"",
        "'",
        "\"$(",
        "{ ",
        "a() ",
        "if a; then ",
        "while a; do ",
        "case a in b) ",
        "[[ ( ",
        "a=(",
        "a[",
        "a=([",
        "<<A\n",
        "a <<-A\n",
        "a <<A;",
        "\\\n",
        "a \\\n",
        "# a\n",
        "a # b\n",
        "\n",
        ";",
        ";;",
        "a;",
        "a|",
        "a &&\n",
        "!",
        "! ",
        "<(",
        "$'",
        "$[",
        "${",
        "}",
        ")",
        "fi ",
        "1",
        "a=b ",
        "a>b ",
        "{a}>",
        "a;b # c\n",
        "coproc ",
        "((a+",
        "$((a+b)) ",
        "`a` ",
        "if a; then b; fi; ",
        "a || { b; c; }; ",
        "case a in b) c;; esac; ",
    ];
    let start = Instant::now();
    for fragment in fragments {
        for source in [
            fragment.repeat(20_000),
            format!("a {}", fragment.repeat(20_000)),
            format!("a \"{}\"", fragment.repeat(20_000)),
        ] {
            let started = Instant::now();
            if let Ok(formatted) = format_file("a.sh", &source) {
                let again = format_file("a.sh", &formatted).unwrap();
                assert!(again == formatted, "unstable: {fragment:?}");
            }
            let taken = started.elapsed();
            assert!(
                taken < Duration::from_secs(5),
                "{fragment:?} took {taken:?}"
            );
        }
    }
    assert!(start.elapsed() < Duration::from_secs(60));
}

#[test]
fn every_prefix_of_a_script_is_read_without_failing() {
    let source = "#!/bin/bash\nset -e\nf() { local a=$(b \"$c\" | d); }\ncase $1 in\na | b) c ;;\n*) d ;;\nesac\nif [[ $a =~ ^b && -n \"${c[@]}\" ]]; then\n  e=(1 `f` $((g+1)))\nfi >&2\nwhile read -r h; do i <<<\"$h\"; done < <(j)\ncat <<'K' | l\n$(m\nK\nfor ((n = 0; n < 1; n++)); do :; done &\n";
    for end in 0..source.len() {
        for part in [&source[..end], &source[end..]] {
            if let Ok(formatted) = format_file("a.sh", part) {
                assert_eq!(format_file("a.sh", &formatted).unwrap(), formatted);
            }
        }
    }
}
