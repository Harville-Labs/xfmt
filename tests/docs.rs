#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use xfmt_lint::Rule;

#[test]
fn the_rules_page_lists_every_rule_once() {
    let page = include_str!("../docs/rules.md");
    let listed: Vec<_> = page
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split('`').next())
        .collect();
    let names: BTreeSet<_> = Rule::ALL.iter().map(|rule| rule.name()).collect();
    assert_eq!(listed.iter().copied().collect::<BTreeSet<_>>(), names);
    assert_eq!(listed.len(), names.len());
}
