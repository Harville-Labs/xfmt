use std::path::Path;

use xfmt_lint::{Finding, Linter};
use xfmt_syntax::{Scanner, for_path};

pub fn findings(path: &str, source: &str) -> Vec<Finding> {
    findings_of(&mut Linter::default(), path, source)
}

pub fn findings_of(linter: &mut Linter, path: &str, source: &str) -> Vec<Finding> {
    let path = Path::new(path);
    let (_, syntax) = for_path(path).unwrap();
    let mut spans = Vec::new();
    Scanner::new(syntax).scan(source.as_bytes(), |span| spans.push(span));
    let mut findings = Vec::new();
    linter.lint(path, syntax, source.as_bytes(), &spans, &mut findings);
    findings
}

pub fn lint(path: &str, source: &str) -> Vec<(&'static str, usize)> {
    findings(path, source)
        .iter()
        .map(|finding| {
            let line = source[..finding.offset].matches('\n').count() + 1;
            (finding.rule.name(), line)
        })
        .collect()
}

pub fn assert_rule(path: &str, rule: &'static str, line: usize, broken: &str, fine: &str) {
    assert_eq!(lint(path, broken), [(rule, line)], "should fire:\n{broken}");
    assert_eq!(lint(path, fine), [], "should stay silent:\n{fine}");
}

fn lines(path: &str, rule: &str, source: &str) -> Vec<usize> {
    let found = lint(path, source).into_iter();
    found
        .filter(|(name, _)| *name == rule)
        .map(|(_, line)| line)
        .collect()
}

pub fn assert_only(path: &str, rule: &str, line: usize, broken: &str, fine: &str) {
    assert_eq!(lines(path, rule, broken), [line], "should fire:\n{broken}");
    assert_eq!(
        lines(path, rule, fine),
        [0; 0],
        "should stay silent:\n{fine}"
    );
}

pub fn assert_fires(path: &str, rule: &str, sources: &[&str]) {
    for source in sources {
        assert_eq!(lines(path, rule, source).len(), 1, "should fire:\n{source}");
    }
}

pub fn assert_silent(path: &str, rule: &str, sources: &[&str]) {
    for source in sources {
        assert_eq!(
            lines(path, rule, source),
            [0; 0],
            "should stay silent:\n{source}"
        );
    }
}
