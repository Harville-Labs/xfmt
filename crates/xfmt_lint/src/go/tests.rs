use xfmt_format::go::{At, Id, Kind, Node, Token};

use super::Check;
use crate::{Rule, proof};

/// Methods of `*testing.T` that can't fail a test.
const HARMLESS: &[&str] = &[
    "Attr", "Chdir", "Cleanup", "Context", "Deadline", "Helper", "Log", "Logf", "Name", "Output",
    "Parallel", "Run", "Setenv", "TempDir",
];

/// How many tokens may name an inner test.
const LONGEST_NAME: usize = 64;

impl Check<'_> {
    /// Reports a test that never checks its result.
    pub(super) fn check_test(&mut self, name: At, signature: Id, body: Id) {
        let title = self.text(name);
        let is_test = title.starts_with("Test") && title != "TestMain";
        let Some(handle) = is_test.then(|| self.test_handle(signature)).flatten() else {
            return;
        };
        let (first, last) = (
            self.tree().first(body).index(),
            self.tree().last(body).index(),
        );
        if last <= first + 2 || self.may_check(handle, first, last) {
            return;
        }
        let start = self.file.tokens()[name.index()].end as usize;
        let end = self.file.tokens()[last].end as usize;
        let text = &self.source.as_bytes()[start..end];
        if !proof::only_has_to_finish(title.as_bytes(), text) {
            self.report_at(Rule::MissingAssertion, name, proof::UNCHECKED);
        }
    }

    /// The name of the parameter `t *testing.T`, when it is the only one.
    fn test_handle(&self, signature: Id) -> Option<&str> {
        let Node::Signature { parameters, .. } = self.tree().node(signature) else {
            return None;
        };
        let Node::Parameters { fields, .. } = self.tree().node(parameters) else {
            return None;
        };
        let &[field] = self.items(fields) else {
            return None;
        };
        let Node::Field { names, of, .. } = self.tree().node(field) else {
            return None;
        };
        let &[name] = self.items(names) else {
            return None;
        };
        (self.source_of(of) == "*testing.T").then(|| self.text(self.tree().first(name)))
    }

    /// Whether a test can fail, waits for a channel, drops a value on purpose, or leaves the check
    /// to another function.
    fn may_check(&self, handle: &str, first: usize, last: usize) -> bool {
        let tokens = self.file.tokens();
        let text = |at: usize| &self.source[tokens[at].start as usize..tokens[at].end as usize];
        (first..last).any(|at| {
            if tokens[at].kind != Kind::Name {
                return tokens[at].kind == Kind::Arrow;
            }
            let name = text(at);
            if name == "_" {
                return true;
            }
            let next = tokens[at + 1].kind;
            if name == handle && tokens[at - 1].kind != Kind::Dot {
                let is_harmless = next == Kind::Dot
                    && HARMLESS.contains(&text(at + 2))
                    && (text(at + 2) != "Run" || runs_function(&tokens[at + 2..last]));
                return next != Kind::Star && !is_harmless;
            }
            let is_call = next == Kind::OpenParenthesis;
            is_call
                && (proof::names_check(name.as_bytes())
                    || name.starts_with("Fatal")
                    || self.names.is_function(name))
        })
    }
}

/// Whether `t.Run(name, func(...` holds the code of the inner test, and doesn't name a function.
fn runs_function(tokens: &[Token]) -> bool {
    let comma = tokens
        .iter()
        .take(LONGEST_NAME)
        .position(|token| token.kind == Kind::Comma);
    comma
        .and_then(|comma| tokens.get(comma + 1))
        .is_some_and(|token| token.kind == Kind::Func)
}
