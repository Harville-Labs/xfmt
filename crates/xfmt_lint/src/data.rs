use xfmt_format::{Mistake, MistakeFinder};
use xfmt_syntax::Syntax;

use crate::{Finding, Rule};

/// Checks a YAML, TOML, JSON or CSS file. The formatter already reports one that cannot be read.
pub(crate) fn check(
    finder: &mut MistakeFinder,
    syntax: &Syntax,
    source: &[u8],
    findings: &mut Vec<Finding>,
) {
    let kept = findings.len();
    let mut report = |mistake, offset| {
        let (rule, message) = describe(mistake);
        findings.push(Finding::new(rule, offset, message));
    };
    if finder.find(syntax, source, &mut report).is_err() {
        findings.truncate(kept);
    }
}

fn describe(mistake: Mistake) -> (Rule, &'static str) {
    match mistake {
        Mistake::DuplicateKey => (
            Rule::DuplicateKey,
            "This key is already set in the same place. Keep one of them.",
        ),
        Mistake::DuplicateTable => (
            Rule::DuplicateKey,
            "This table is already defined. Put its keys together, or rename one of them.",
        ),
        Mistake::UndefinedAlias => (
            Rule::UndefinedAlias,
            "No anchor above has this name. Add `&name` to the value it repeats, or quote it if it is text.",
        ),
        Mistake::AmbiguousBoolean => (
            Rule::AmbiguousBoolean,
            "Some parsers read this as a boolean and others as text. Use `true` or `false`, or quote it.",
        ),
        Mistake::DuplicateProperty => (
            Rule::DuplicateKey,
            "This property is already set in the same rule. Keep one of them.",
        ),
        Mistake::OverriddenProperty => (
            Rule::OverriddenProperty,
            "A shorthand further down in this rule sets this property again. Delete this one, or move it below the shorthand.",
        ),
        Mistake::UnknownProperty => (
            Rule::UnknownProperty,
            "CSS has no property with this name, so browsers skip it. Correct the name, or start it with `--` if it is your own.",
        ),
        Mistake::EmptyRule => (Rule::EmptyBlock, "This rule has nothing in it. Delete it."),
        Mistake::InvalidColor => (
            Rule::InvalidValue,
            "This is not a color, so browsers skip the declaration. Write 3, 4, 6 or 8 hexadecimal digits after the `#`.",
        ),
        Mistake::UnknownUnit => (
            Rule::InvalidValue,
            "CSS has no such unit, so browsers skip the declaration. Correct the unit.",
        ),
    }
}
