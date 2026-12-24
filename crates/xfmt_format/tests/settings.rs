#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{format_file, format_styled};
use xfmt_format::Style;

const EVERY: &[(&str, &str)] = &[
    (
        "a.py",
        "def f(alpha, beta):\n    if alpha:\n        return gather(alpha, beta, gamma=[delta, epsilon])\n",
    ),
    (
        "a.rs",
        "fn f(alpha: A) {\n    if alpha {\n        gather(alpha, beta, &[delta, epsilon, zeta]);\n    }\n}\n",
    ),
    (
        "a.c",
        "int f(int alpha) {\n    if (alpha) {\n        gather(alpha, beta, delta, epsilon, zeta);\n    }\n}\n",
    ),
    (
        "a.ts",
        "function f(alpha) {\n  if (alpha) {\n    gather(alpha, beta, [delta, epsilon, zeta]);\n  }\n}\n",
    ),
    (
        "a.svelte",
        "<script>\n  if (alpha) {\n    gather(alpha, beta, [delta, epsilon, zeta]);\n  }\n</script>\n",
    ),
    (
        "a.yaml",
        "alpha:\n  beta:\n    - gather: [delta, epsilon, zeta, eta, theta]\n      iota: |\n        text\n",
    ),
    (
        "a.toml",
        "alpha = [\"delta\", \"epsilon\", \"zeta\", \"eta\", \"theta\"]\n",
    ),
    (
        "a.json",
        "{\n  \"alpha\": [\"delta\", \"epsilon\", \"zeta\", \"eta\", \"theta\"]\n}\n",
    ),
    (
        "a.css",
        "@media print {\n  a,\n  b {\n    font-family: alpha, beta, gamma, delta, epsilon;\n  }\n}\n",
    ),
    (
        "a.sh",
        "if alpha; then\n  case $beta in\n    a) gather ;;\n  esac\nfi\n",
    ),
    (
        "a.tf",
        "alpha \"beta\" {\n  gather {\n    delta = 1\n  }\n}\n",
    ),
    (
        "Dockerfile",
        "FROM alpha\nRUN gather \\\n    beta \\\n    delta\n",
    ),
];

fn style(indent_width: usize, line_width: usize) -> Style {
    Style {
        indent_width: Some(indent_width),
        line_width,
        ..Style::default()
    }
}

fn indents(text: &str) -> impl Iterator<Item = usize> {
    text.lines()
        .map(|line| line.len() - line.trim_start().len())
}

#[test]
fn every_language_indents_by_the_setting_with_spaces_only() {
    for &(file, source) in EVERY {
        for width in 1..=8 {
            let text = format_styled(file, source, style(width, 320)).unwrap();
            let least = indents(&text).filter(|&indent| indent > 0).min();
            let expected = if file == "a.toml" { None } else { Some(width) };
            assert_eq!(least, expected, "{file} {width}\n{text}");
            assert!(!text.contains('\t'), "{file} {width}\n{text}");
        }
    }
}

#[test]
fn every_language_breaks_lines_at_the_setting() {
    let wraps = |file: &str| !["a.sh", "a.tf", "Dockerfile"].contains(&file);
    for &(file, source) in EVERY.iter().filter(|(file, _)| wraps(file)) {
        let wide = format_styled(file, source, style(2, 100)).unwrap();
        let narrow = format_styled(file, source, style(2, 40)).unwrap();
        let widest = |text: &str| text.lines().map(str::len).max().unwrap();
        assert!(widest(&wide) > 40, "{file}\n{wide}");
        assert!(widest(&narrow) <= 40, "{file}\n{narrow}");
    }
}

#[test]
fn a_second_run_changes_nothing_and_the_usual_settings_bring_the_usual_layout_back() {
    for &(file, source) in EVERY {
        let usual = format_file(file, source).unwrap();
        for width in [1, 3, 8] {
            for line in [40, 80, 120, 320] {
                let style = style(width, line);
                let text = format_styled(file, source, style).unwrap();
                let again = format_styled(file, &text, style).unwrap();
                assert_eq!(again, text, "{file} {width} {line}");
            }
            let text = format_styled(file, source, style(width, 100)).unwrap();
            assert_eq!(format_file(file, &text).unwrap(), usual, "{file} {width}");
        }
    }
}

#[test]
fn a_depth_that_is_not_set_is_the_usual_one_of_the_language() {
    for &(file, source) in EVERY {
        let is_deep = ["a.py", "a.rs", "a.c", "Dockerfile"].contains(&file);
        let usual = style(if is_deep { 4 } else { 2 }, 100);
        let expected = format_styled(file, source, usual).unwrap();
        assert_eq!(format_file(file, source).unwrap(), expected, "{file}");
    }
}

#[test]
fn go_ignores_both_settings() {
    let source = "package a\n\nfunc f() {\n\tgather(alpha, beta, gamma, delta, epsilon)\n}\n";
    let text = format_styled("a.go", source, style(3, 40)).unwrap();
    assert_eq!(text, source);
}

#[test]
fn yaml_dashes_stay_two_columns_wide_and_a_text_block_says_how_deep_it_is() {
    let source = "a:\n  - b: 1\n    c:\n      d: |2\n          e\n        f\n";
    let expected =
        "a:\n    - b: 1\n      c:\n          d: |4\n                e\n              f\n";
    let text = format_styled("a.yaml", source, style(4, 100)).unwrap();
    assert_eq!(text, expected);
}

#[test]
fn what_follows_a_question_mark_or_a_bar_is_aligned_with_its_first_word() {
    let source = "const a = beta ? gather(delta, epsilon, zeta) : {\n// why\neta: 1 };\ntype A = | {\nb: 1 } | ((alpha: string, beta: string) => void);\n";
    let expected = "const a = beta\n    ? gather(delta, epsilon, zeta)\n    : {\n          // why\n          eta: 1,\n      };\ntype A =\n    | {\n          b: 1;\n      }\n    | ((\n          alpha: string,\n          beta: string,\n      ) => void);\n";
    let text = format_styled("a.ts", source, style(4, 40)).unwrap();
    assert_eq!(text, expected);
}

#[test]
fn rust_scales_its_smaller_widths_with_lines_wider_than_usual() {
    let call = |width: usize| format!("fn f() {{\n    g({}, b);\n}}\n", "a".repeat(width - 3));
    for (line, widest) in [(80, 60), (100, 60), (105, 66), (120, 72), (125, 78)] {
        let fits = |width| {
            let source = call(width);
            format_styled("a.rs", &source, style(4, line)).unwrap() == source
        };
        assert!(fits(widest), "{line}");
        assert!(!fits(widest + 1), "{line}");
    }
}

#[test]
fn rust_breaks_an_empty_call_that_does_not_fit_as_rustfmt_does() {
    let source = "fn f() {\n    g(|a| h(segments(path.iter().copied()), *transform, false));\n}\n";
    let expected = "fn f() {\n        g(|a| {\n                h(\n                        segments(\n                                path.iter()\n                                        .copied(\n                                        ),\n                        ),\n                        *transform,\n                        false,\n                )\n        });\n}\n";
    let text = format_styled("a.rs", source, style(8, 48)).unwrap();
    assert_eq!(text, expected);
}

#[test]
fn hostile_input_ends_in_linear_time_with_extreme_settings() {
    let fragments = [
        "(",
        "[",
        "{",
        "f(",
        "a:\n",
        "- ",
        "a,",
        "a.b()",
        "a+",
        "|a| ",
        "() => ",
        "if a {",
        "a: [",
        "a{",
        "\"a\",",
        "if a; then ",
        "\n",
        "/*",
        "a = ",
    ];
    let start = Instant::now();
    for &(file, _) in EVERY {
        for (width, line) in [(1, 40), (8, 40), (1, 320), (8, 320)] {
            for fragment in fragments {
                let _ = format_styled(file, &fragment.repeat(10_000), style(width, line));
                let nested = format!("{}a{}", "f(".repeat(60), ")".repeat(60));
                let _ = format_styled(file, &nested, style(width, line));
            }
        }
    }
    assert!(start.elapsed().as_secs() < 60, "took {:?}", start.elapsed());
}
