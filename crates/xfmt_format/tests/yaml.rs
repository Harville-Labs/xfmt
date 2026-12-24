#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.yaml", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[track_caller]
fn is_refused(source: &str, reason: &str) {
    let problem = format_file("a.yaml", source).unwrap_err();
    assert!(problem.reason.contains(reason), "{source:?}: {problem}");
}

#[test]
fn mappings_and_sequences_take_two_spaces() {
    formats(
        "a:\n    b:   1\n    c:\n    - d: 1\n      e: 2\n    -   f\n",
        "a:\n  b: 1\n  c:\n    - d: 1\n      e: 2\n    - f\n",
    );
    formats("a:\n-   - 1\n    - 2\n", "a:\n  - - 1\n    - 2\n");
    formats("a :   1\nb:\n   x\n", "a: 1\nb: x\n");
    formats("a: 1\r\nb: 2\r\n", "a: 1\nb: 2\n");
    formats("\n\na: 1\n\n\n\nb: 2\n\n\n", "a: 1\n\nb: 2\n");
    formats("a:\n\n  b: 1", "a:\n  b: 1\n");
    formats("", "");
}

#[test]
fn a_plain_scalar_never_gains_or_loses_quotes() {
    stays(concat!(
        "a: no\nb: on\nc: 1.10\nd: 0755\ne: ~\nf:\ng: null\nh: 1e3\ni: 12:30:45\n",
        "j: 2001-12-14\nk: \"no\"\nl: \"1.10\"\nm: \"~\"\nn: \"\"\no: .inf\non: y\n",
        "p: http://x.y/#z\nq: -x\nr: a#b\ns: ${{ matrix.os }}\nt: 100%\n",
    ));
}

#[test]
fn quotes_are_double_unless_that_needs_more_escapes() {
    formats("a: 'x'\nb: 'it''s'\n", "a: \"x\"\nb: \"it's\"\n");
    stays("a: 'say \"x\"'\nb: 'C:\\path'\nc: \"\\t\\u00e9\"\n");
}

#[test]
fn quotes_around_text_that_a_tool_fills_in_are_kept() {
    stays("a: '{{ .Tag }}'\nb: \"{{ .Tag }}\"\nc: '${HOME}/x'\nd: '{% x %}'\n");
    formats("a: '${{ x }}'\n", "a: \"${{ x }}\"\n");
}

#[test]
fn block_scalars_keep_their_text() {
    formats(
        "a: |\n      x\n        y  \n\n      z\nb: >-\n x\n\n\n y\n",
        "a: |\n  x\n    y  \n\n  z\nb: >-\n  x\n\n\n  y\n",
    );
    stays("a: |+\n  x\n\n\nb: 1\n");
    stays("a: |-\n  x\nb: |\nc: >+\n");
    formats("a: |2\n    x\n   y\n", "a: |2\n    x\n   y\n");
    stays("- |  # why\n  # text\n  {{ x }}\n");
    formats("a:\n    b: |\n        x\n", "a:\n  b: |\n    x\n");
}

#[test]
fn a_block_scalar_that_ends_without_a_line_break_does_not_gain_one() {
    formats("a: |\n    x", "a: |\n  x");
    formats("a: |-\n    x", "a: |-\n  x\n");
}

#[test]
fn scalars_over_several_lines_keep_their_words_and_blank_lines() {
    formats(
        "a: one\n      two\n\n      three\nb: \"x\n   y\"\n",
        "a: one\n  two\n\n  three\nb: \"x\n  y\"\n",
    );
}

#[test]
fn anchors_aliases_tags_and_merge_keys_are_kept() {
    stays(concat!(
        "a: &x\n  b: 1\nc:\n  <<: *x\n  d: !!str 1\ne: !Ref x\nf: !Sub\n  - g\n",
        "h:\n  - &y 1\n  - *y\n  - !t &z 2\n*y : 3\n",
    ));
}

#[test]
fn documents_directives_and_markers_are_kept() {
    stays("%YAML 1.2\n---\na: 1\n...\n---\nb: 2\n---\n# only a comment\n");
    formats(
        "---\n\na:   1\n---   # why\nx\n",
        "---\na: 1\n---  # why\nx\n",
    );
    stays("!!map\na: 1\n");
}

#[test]
fn comments_stay_with_their_neighbours() {
    formats(
        "# a\na: # b\n    # c\n    b: 1 # d\n    # e\n# f\nc:\n- 1\n# g\n- 2\n",
        "# a\na:  # b\n  # c\n  b: 1  # d\n  # e\n# f\nc:\n  - 1\n  # g\n  - 2\n",
    );
    formats(
        "a:\n- b\n#- c\n\n# next\nd: 1\n",
        "a:\n  - b\n#- c\n\n# next\nd: 1\n",
    );
}

#[test]
fn comments_lined_up_on_purpose_stay_lined_up() {
    formats(
        "a: 1      # x\nbbb: 22   # y\n          # z\nc: 3 # w\n",
        "a: 1     # x\nbbb: 22  # y\n         # z\nc: 3  # w\n",
    );
    formats("a: 1 # x\nbbb: 22 # y\n", "a: 1  # x\nbbb: 22  # y\n");
}

#[test]
fn a_flux_marker_has_the_single_space_that_flux_writes() {
    let marker = r#"# {"$imagepolicy": "flux-system:a"}"#;
    let written = format!("image: a:1 {marker}\nb: 2  # c\n");
    formats(&format!("image: a:1   {marker}\nb: 2 # c\n"), &written);
    stays(&written);
    stays(&format!(
        "- image: a:1 {marker}\n- image: long:22 {marker}\n"
    ));
}

#[test]
fn a_collection_in_brackets_breaks_only_when_it_is_too_long() {
    formats(
        "a: [ 1,2 ,3 ]\nb: {x: 1,y: [ ]}\nc: [\n  1\n]\n",
        "a: [1, 2, 3]\nb: {x: 1, y: []}\nc: [1]\n",
    );
    formats("a: { { b: 1 }: 2 }\n", "a: { {b: 1}: 2 }\n");
    let long = "x".repeat(60);
    formats(
        &format!("a: [{long}, {long}]\n"),
        &format!("a:\n  [\n    {long},\n    {long},\n  ]\n"),
    );
    formats("a: [\n  1, # x\n  y]\n", "a: [\n    1,  # x\n    y,\n  ]\n");
}

#[test]
fn every_line_of_a_collection_in_brackets_is_deeper_than_its_key() {
    let long = "x".repeat(60);
    formats(
        &format!("a:\n  b: [\n    {long},\n    {long}\n  ]\n"),
        &format!("a:\n  b:\n    [\n      {long},\n      {long},\n    ]\n"),
    );
    formats(
        "a:\n  - b: [\n    1, # x\n    2\n    ]\n",
        "a:\n  - b: [\n        1,  # x\n        2,\n      ]\n",
    );
    formats(
        &format!("- [\n{long},\n{long}\n]\n"),
        &format!("- [\n    {long},\n    {long},\n  ]\n"),
    );
    formats(
        &format!("a: {{\n  b: {{ c: {long}, d: {long} }}\n}}\n"),
        &format!("a:\n  {{\n    b: {{\n      c: {long},\n      d: {long},\n    }},\n  }}\n"),
    );
}

#[test]
fn templates_are_refused_as_templates() {
    let templates = [
        "a: {{ .Values.x }}\n",
        "{{- if .Values.x }}\na:   1\n{{- end }}\n",
        "a:\n  {{- toYaml . | nindent 2 }}\n",
        "{% if x %}\na:   1\n{% endif %}\n",
        "{{ x }}: 1\n",
        "a: x-{{ y }}\n",
        "a: [{{ x }}]\n",
    ];
    for source in templates {
        let problem = format_file("a.yaml", source).unwrap_err();
        assert!(problem.is_intended(), "{source:?}: {problem}");
    }
}

#[test]
fn a_file_with_an_ignore_marker_is_left_alone() {
    stays("a:   1\n# prettier-ignore\nb: [1,2]\n");
    formats(
        "a:   1 # not prettier-ignore\n",
        "a: 1  # not prettier-ignore\n",
    );
}

#[test]
fn what_parsers_read_in_different_ways_is_refused() {
    is_refused("a:\n\tb: 1\n", "a tab is used as indentation");
    is_refused("a: b: c\n", "a value has a `: ` in it");
    is_refused("a:\n    b: 1\n  c: 2\n", "matches nothing above");
    is_refused("? a\n: b\n", "a key is written with `?`");
    is_refused("a: \"x\n", "a string is not closed");
    is_refused("a: [1, 2\n", "a bracket is not closed");
    is_refused("a: [1 2, b: ]\n", "has no value");
    is_refused("a: @x\n", "needs quotes");
    is_refused("a: \"x\u{2028}y\"\n", "in different ways");
    is_refused("a: 1\nb\n", "a key is missing its `:`");
}

#[test]
fn hostile_input_takes_linear_time_and_bounded_stack() {
    let size = 200_000;
    let deep: String = (0..2_000).map(|n| " ".repeat(n) + "a:\n").collect();
    let sources = [
        "[".repeat(size),
        "{a: ".repeat(size),
        format!("a: {}{}", "[".repeat(100), "]".repeat(100)),
        "- ".repeat(size),
        "&a ".repeat(size),
        "!".repeat(size),
        "'".repeat(size),
        "\"\\".repeat(size),
        "a: 'x\n".repeat(size),
        "a: \"\n".repeat(size),
        "a: |\n".repeat(size),
        "# x\n".repeat(size),
        "a: 1 # x\n".repeat(size),
        "a: x\n\n".repeat(size),
        format!("a: x{}", "\n".repeat(size)),
        format!("a: |{}", "\n  ".repeat(size)),
        format!("a: x\n{}", "  y\n".repeat(size)),
        format!("a: [{}]", "x, ".repeat(size)),
        format!("a: [{}]", "[[x], y],\n".repeat(size)),
        format!("a: {}{}", "[x, ".repeat(120), "]".repeat(120)),
        "---\n".repeat(size),
        "{{".repeat(size),
        deep,
    ];
    for source in sources {
        let start = Instant::now();
        let _ = format_file("a.yaml", &source);
        let shown: String = source.chars().take(12).collect();
        assert!(start.elapsed().as_secs() < 5, "{shown} took too long");
    }
}
