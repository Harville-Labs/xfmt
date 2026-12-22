use xfmt_format::{Mistake, MistakeFinder};
use xfmt_syntax::Syntax;

use crate::{Finding, Rule};

/// Checks a YAML or TOML file. The formatter already reports one that cannot be read.
pub(crate) fn check(
    finder: &mut MistakeFinder,
    syntax: &Syntax,
    source: &[u8],
    findings: &mut Vec<Finding>,
) {
    let kept = findings.len();
    let mut report = |mistake, offset| {
        let (rule, message) = describe(mistake);
        findings.push(Finding {
            rule,
            offset,
            message: message.to_owned(),
        });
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
    }
}
