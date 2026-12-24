use xfmt_format::go::{Id, Kind, Node, Token};

use super::{Call, Check, errors::names_error};
use crate::Rule;

const VERB: &str = "This only copies the text of the error, so `errors.Is` and `errors.As` can't find it any more. Write `%w` for it. If callers must not depend on it, write `err.Error()`.";
const REPLACED: &str = "This drops the error, which says what went wrong. Add it: `fmt.Errorf(\"read config: %w\", err)`.";

/// Parts of calls that reach out of the program, where the error is all there is to go by.
const OUTSIDE: &[&str] = &[
    "ctx",
    "os.",
    "ioutil.",
    "io.",
    "http.",
    "net.Dial",
    "net.Listen",
    "exec.",
    "sql.",
    "json.",
    "yaml.",
    "toml.",
    "client.",
];
const FARTHEST_CONDITION: usize = 64;

impl Check<'_> {
    /// Reports `fmt.Errorf("read: %v", err)`.
    pub(super) fn check_wrapped_error(&mut self, id: Id, call: &Call) {
        if !call.is("fmt", "Errorf") || self.place.holds_test_code || call.has_ellipsis {
            return;
        }
        let Some((&format, values)) = call.arguments.split_first() else {
            return;
        };
        let is_plain = self.string(format).is_some_and(|format| {
            !format.contains("%w")
                && ["%v", "%s", "%+v", "%q"]
                    .iter()
                    .any(|verb| format.contains(verb))
        });
        let holds_error = || {
            let mut names = values.iter().filter_map(|&value| self.name(value));
            names.any(|name| names_error(name) && !self.may_be_nil(id, name))
        };
        if is_plain && holds_error() {
            self.report(Rule::LostCause, id, VERB);
        }
    }

    /// Whether the condition above is about something else, so that the error may be `nil`.
    fn may_be_nil(&self, id: Id, name: &str) -> bool {
        let tokens = &self.file.tokens()[..self.tree().first(id).index()];
        let above = &tokens[tokens.len().saturating_sub(FARTHEST_CONDITION)..];
        let is_name = |token: &Token| {
            token.kind == Kind::Name
                && &self.source[token.start as usize..token.end as usize] == name
        };
        let Some(condition) = above.iter().rposition(|token| token.kind == Kind::If) else {
            return false;
        };
        let mut header = above[condition..]
            .iter()
            .take_while(|token| token.kind != Kind::OpenBrace);
        let is_compared = above
            .windows(2)
            .any(|pair| is_name(&pair[0]) && matches!(pair[1].kind, Kind::NotEqual | Kind::Equal));
        !is_compared && !header.any(is_name)
    }

    /// Reports `if err != nil { return errors.New("failed") }` after a call to a file, a server or
    /// a program.
    pub(super) fn check_replaced_error(&mut self, before: Option<Id>, id: Id) {
        let Node::If {
            setup,
            condition,
            body,
            ..
        } = self.tree().node(id)
        else {
            return;
        };
        if self.place.holds_test_code || !self.is_error_check(condition) {
            return;
        }
        let Node::Binary { left, .. } = self.tree().node(condition) else {
            return;
        };
        let error = self.name(left).unwrap_or_default();
        let is_outside = setup
            .or(before)
            .is_some_and(|source| reaches_outside(self.source_of(source)));
        if !is_outside {
            return;
        }
        if let Some(value) = self.replacement(body, error) {
            self.report(Rule::LostCause, value, REPLACED);
        }
    }

    /// The new error in a body that only returns one and never mentions the old one.
    fn replacement(&self, body: Id, error: &str) -> Option<Id> {
        let Node::Block(list) = self.tree().node(body) else {
            return None;
        };
        let &[statement] = self.items(list) else {
            return None;
        };
        let Node::Return(values) = self.tree().node(statement) else {
            return None;
        };
        let &value = self.items(values).last()?;
        let call = self.call(value)?;
        let format = call
            .arguments
            .first()
            .and_then(|&format| self.string(format));
        let is_new = call.is("errors", "New")
            || (call.is("fmt", "Errorf") && format.is_some_and(|format| !format.contains("%w")));
        let (first, last) = (self.tree().first(body), self.tree().last(body));
        let mut tokens = self.file.tokens()[first.index()..=last.index()].iter();
        let keeps_error =
            tokens.any(|token| &self.source[token.start as usize..token.end as usize] == error);
        (is_new && !keeps_error).then_some(value)
    }
}

/// Whether a statement calls something outside the program, and doesn't only ask if a file exists.
fn reaches_outside(statement: &str) -> bool {
    let is_question = statement.contains("Stat(") || statement.contains("Getenv(");
    !is_question
        && OUTSIDE.iter().any(|part| {
            let mut found = statement.match_indices(part);
            found.any(|(at, _)| {
                let before = statement[..at].chars().next_back();
                !before.is_some_and(|letter| letter.is_alphanumeric() || letter == '_')
            })
        })
}
