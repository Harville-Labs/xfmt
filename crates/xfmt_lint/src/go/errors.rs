use xfmt_format::go::{Id, Kind, List, Node};

use super::{Call, Check, Step};
use crate::Rule;

const EMPTY: &str = "This drops the error. Return it with context, as in `fmt.Errorf(\"read config: %w\", err)`, or handle it.";
const BLANK: &str = "`_` drops the error, and the other value is `nil` when this fails, so using it crashes. Check it: `if err != nil { return err }`.";
const UNUSED: &str = "Nothing checks this error, so the program goes on without the data. Check it: `if err := ...; err != nil { return err }`. If it really doesn't matter, write `_ =` before it.";
const UNCHECKED: &str = "Nothing checks the error of this call, because `go` and `defer` drop it. Handle it in a function: `defer func() { if err := ...; err != nil { ... } }()`. If it really doesn't matter, write `_ =` before the call there.";
const PANIC: &str = "This stops the whole program, although the function can return the error. Return it: `return fmt.Errorf(\"read config: %w\", err)`.";
const PLACEHOLDER: &str = "Implement this now, or delete the code path that reaches it.";

const LONGEST_STUB: usize = 256;
const FARTHEST_CONDITION: usize = 32;

/// Functions whose result is `nil` when they fail, so the next line crashes.
const GIVES_NIL: &[(&str, &[&str])] = &[
    (
        "net/http",
        &[
            "NewRequest",
            "NewRequestWithContext",
            "Get",
            "Head",
            "Post",
            "PostForm",
        ],
    ),
    ("net/url", &["Parse", "ParseRequestURI"]),
    ("os", &["Open", "Create", "OpenFile", "Stat", "Lstat"]),
];

/// Functions that only return an error, whose failure loses data.
const LOSES_DATA: &[(&str, &[&str])] = &[
    ("encoding/json", &["Unmarshal"]),
    ("encoding/xml", &["Unmarshal"]),
    ("gopkg.in/yaml.v2", &["Unmarshal"]),
    ("gopkg.in/yaml.v3", &["Unmarshal"]),
    ("io/ioutil", &["WriteFile"]),
    ("os", &["WriteFile", "Rename", "Chdir"]),
];

fn lists(table: &[(&str, &[&str])], call: &Call) -> bool {
    let mut packages = table.iter().filter(|(package, _)| *package == call.package);
    packages.any(|(_, names)| names.contains(&call.name))
}

pub(super) fn names_error(name: &str) -> bool {
    name == "err" || name.ends_with("Err") || name.ends_with("Error") && name.len() > 5
}

impl<'a> Check<'a> {
    /// Checks a statement in a block and the one after it.
    pub(super) fn check_dropped_errors(&mut self, statement: Id, next: Option<Id>) {
        if self.place.holds_test_code {
            return;
        }
        match self.tree().node(statement) {
            Node::Expression(value) | Node::Go(value) | Node::Defer(value) => {
                let Some(call) = self.call(value) else { return };
                if lists(LOSES_DATA, &call) {
                    let is_waiting = !matches!(self.tree().node(statement), Node::Expression(_));
                    let message = if is_waiting { UNCHECKED } else { UNUSED };
                    self.report(Rule::SwallowedError, value, message);
                }
                self.check_dropped_result(value, &call);
            }
            Node::Assign { left, right, .. } => {
                let checks_nil = || next.is_some_and(|next| self.source_of(next).contains("= nil"));
                if self.drops_nil(left, right) && !checks_nil() {
                    self.report(Rule::SwallowedError, statement, BLANK);
                }
            }
            _ => {}
        }
    }

    /// Whether this is `a, _ := f(b)`, where `a` is `nil` when `f` fails.
    fn drops_nil(&self, left: List, right: List) -> bool {
        let (&[first, last], &[value]) = (self.items(left), self.items(right)) else {
            return false;
        };
        let is_dropped = self.name(last) == Some("_") && self.name(first) != Some("_");
        is_dropped
            && self.call(value).is_some_and(|call| {
                lists(GIVES_NIL, &call) && !call.arguments.iter().all(|&id| self.is_known(id))
            })
    }

    /// Whether this is fixed in the source, or the text of a value that was parsed before.
    fn is_known(&self, value: Id) -> bool {
        self.tree().node(value) == Node::Literal
            || self
                .name(value)
                .is_some_and(|name| self.names.is_constant(name))
            || self.call(value).is_some_and(|call| call.name == "String")
    }

    /// Reports `if err != nil {}`. A comment in the braces says why nothing happens.
    pub(super) fn check_empty_if(&mut self, id: Id, condition: Id, body: Id) {
        let Node::Block(list) = self.tree().node(body) else {
            return;
        };
        let inside = self.source_of(body);
        if !list.is_empty() || !inside[1..inside.len() - 1].trim().is_empty() {
            return;
        }
        if self.is_error_check(condition) {
            self.report(Rule::SwallowedError, id, EMPTY);
        } else {
            let message = "This `if` does nothing. Delete it, or write what is missing.";
            self.report(Rule::EmptyBlock, id, message);
        }
    }

    /// Whether this is `err != nil`.
    pub(super) fn is_error_check(&self, condition: Id) -> bool {
        let Node::Binary {
            left,
            operator,
            right,
            ..
        } = self.tree().node(condition)
        else {
            return false;
        };
        self.kind(operator) == Kind::NotEqual
            && self.name(right) == Some("nil")
            && self.name(left).is_some_and(names_error)
    }

    pub(super) fn check_panic(&mut self, step: Step, call: &Call) {
        let id = step.id;
        if call.target.is_some() || call.name != "panic" || self.place.holds_test_code {
            return;
        }
        let &[argument] = call.arguments else { return };
        let text = self
            .string(argument)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_unfinished = [
            "not implemented",
            "unimplemented",
            "not yet implemented",
            "todo",
            "implement me",
        ]
        .iter()
        .any(|words| text.starts_with(words))
            && !text.contains("implemented for ");
        if is_unfinished {
            if !self.traits().is_for_some_systems && !self.is_one_line_function(id) {
                self.report(Rule::Placeholder, id, PLACEHOLDER);
            }
        } else if step.returns_error && !self.may_panic(id) && self.holds_error(argument) {
            self.report(Rule::Panic, id, PANIC);
        }
    }

    /// Whether this is all of a function on one line, a stub that is there to fit an interface.
    fn is_one_line_function(&self, id: Id) -> bool {
        let end = self.start(id);
        let before = &self.source.as_bytes()[end.saturating_sub(LONGEST_STUB)..end];
        let mut lines = before.rsplitn(2, |&byte| byte == b'\n');
        let line = lines.next();
        lines.next().is_some() && line.is_some_and(|line| line.starts_with(b"func "))
    }

    /// Whether the name of the function or the condition above says that this may panic, such as
    /// `if debug` or `case PanicOnError`.
    fn may_panic(&self, id: Id) -> bool {
        let tokens = &self.file.tokens()[..self.tree().first(id).index()];
        let above = tokens.iter().rev().take(FARTHEST_CONDITION);
        let words = above.map(|token| &self.source[token.start as usize..token.end as usize]);
        [self.function].into_iter().chain(words).any(|word| {
            let word = word.to_ascii_lowercase();
            ["must", "debug", "panic"]
                .iter()
                .any(|part| word.contains(part))
        })
    }

    /// Whether this is `err`, or a call with it such as `fmt.Sprintf("...", err)`.
    fn holds_error(&self, value: Id) -> bool {
        let last = self
            .call(value)
            .and_then(|call| call.arguments.last().copied());
        self.name(last.unwrap_or(value)) == Some("err")
    }
}
