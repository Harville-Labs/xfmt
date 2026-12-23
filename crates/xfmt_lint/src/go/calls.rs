use xfmt_format::go::{Id, Kind, Node};

use super::Check;
use crate::{Rule, security::names_secret};

const DEBUG: &str = "Delete this debugging leftover, or use the project's logger.";
const TIMEOUT: &str = "This waits forever if the server never answers. Use a client with a timeout: `http.Client{Timeout: 10 * time.Second}`.";
const CLIENT: &str = "A client without `Timeout` waits forever if the server never answers. Add one: `http.Client{Timeout: 10 * time.Second}`.";
const FILE: &str = "Another program can create this file first, because its name is fixed. Use `os.CreateTemp` or `os.MkdirTemp`.";
const RANDOM: &str = "`math/rand` is predictable, so an attacker can guess this secret. Use `crypto/rand`, for example `rand.Text()`.";
const DURATION: &str =
    "A plain number counts nanoseconds, so this hardly waits. Say the unit: `10 * time.Second`.";

impl Check<'_> {
    pub(super) fn check_call(&mut self, id: Id) {
        let Some(call) = self.call(id) else { return };
        if call.package.is_empty() {
            let is_builtin = call.target.is_none() && matches!(call.name, "println" | "print");
            if is_builtin && !self.place.holds_test_code {
                self.report(Rule::Debug, id, DEBUG);
            }
            return;
        }
        match (call.package, call.name) {
            ("github.com/davecgh/go-spew/spew", "Dump") => {
                self.report(Rule::Debug, id, DEBUG);
            }
            ("time", "Sleep" | "After" | "NewTimer" | "NewTicker" | "Tick") => {
                let &[value] = call.arguments else { return };
                let is_number = self.tree().node(value) == Node::Literal
                    && self.kind(self.tree().first(value)) == Kind::Integer;
                if is_number && !matches!(self.source_of(value), "0" | "1") {
                    self.report(Rule::BareDuration, value, DURATION);
                }
            }
            ("strings" | "bytes", "Trim" | "TrimLeft" | "TrimRight") => {
                self.check_trimmed(id);
            }
            _ if self.place.holds_test_code => {}
            ("net/http", "Get" | "Head" | "Post" | "PostForm") if !self.traits.is_script => {
                self.report(Rule::MissingTimeout, id, TIMEOUT);
            }
            ("os", "Create" | "OpenFile" | "WriteFile" | "Mkdir" | "MkdirAll")
            | ("io/ioutil", "WriteFile") => {
                let is_shared = call.arguments.first().is_some_and(|&path| {
                    let mut path = path;
                    while let Node::Binary { left, .. } = self.tree().node(path) {
                        path = left;
                    }
                    self.string(path)
                        .is_some_and(|path| path.starts_with("/tmp/"))
                });
                if is_shared {
                    self.report(Rule::PredictableFile, id, FILE);
                }
            }
            ("math/rand" | "math/rand/v2", _) if names_secret(self.function.as_bytes()) => {
                self.report(Rule::WeakRandom, id, RANDOM);
            }
            _ => {}
        }
    }

    /// Reports `strings.TrimLeft(a, "data:")`, which takes the text for a set of characters.
    fn check_trimmed(&mut self, id: Id) {
        let Some(call) = self.call(id) else { return };
        let &[_, cut] = call.arguments else { return };
        let Some(cut) = self.string(cut) else { return };
        let mut letters: Vec<char> = cut.chars().collect();
        letters.sort_unstable();
        let is_repeated = letters
            .windows(2)
            .any(|pair| pair[0] == pair[1] && pair[0].is_alphanumeric());
        if is_repeated && !cut.contains('\\') {
            let message = format!(
                "`{}` removes any of these characters, in any order. Use `strings.TrimPrefix` or `strings.TrimSuffix` to remove the whole text.",
                call.name
            );
            self.report(Rule::StripCharacters, id, message);
        }
    }

    /// Checks a composite literal such as `http.Client{}`.
    pub(super) fn check_literal(&mut self, id: Id) {
        let Node::Composite {
            of: Some(of),
            elements,
            ..
        } = self.tree().node(id)
        else {
            return;
        };
        let Node::Selector { target, name } = self.tree().node(of) else {
            return;
        };
        let package = self.name(target).and_then(|name| self.names.package(name));
        let key = |field: &str| {
            self.items(elements)
                .iter()
                .find_map(|&element| match self.tree().node(element) {
                    Node::Pair { key, value, .. } if self.name(key) == Some(field) => Some(value),
                    _ => None,
                })
        };
        match (package, self.text(name)) {
            (Some("net/http"), "Client") => {
                let is_limited = key("Timeout").is_some()
                    || key("Transport").is_some()
                    || self.traits.limits_requests;
                if !is_limited && !self.place.holds_test_code {
                    self.report(Rule::MissingTimeout, id, CLIENT);
                }
            }
            (Some("crypto/tls"), "Config") => {
                let checks_itself = self.traits.checks_certificates;
                let skipped = key("InsecureSkipVerify");
                if let Some(value) = skipped
                    && self.name(value) == Some("true")
                    && !checks_itself
                {
                    self.report_tls(value);
                }
            }
            _ => {}
        }
    }
}
