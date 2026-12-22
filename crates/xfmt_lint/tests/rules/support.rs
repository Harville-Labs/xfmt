use std::path::Path;

use xfmt_lint::{Finding, Linter};
use xfmt_syntax::{Scanner, for_path};

pub fn findings(path: &str, source: &str) -> Vec<Finding> {
    let path = Path::new(path);
    let (_, syntax) = for_path(path).unwrap();
    let mut spans = Vec::new();
    Scanner::new(syntax).scan(source.as_bytes(), |span| spans.push(span));
    let mut findings = Vec::new();
    Linter::default().lint(path, syntax, source.as_bytes(), &spans, &mut findings);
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
