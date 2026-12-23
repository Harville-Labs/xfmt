use xfmt_format::go::{Id, Kind, List, Node};

use super::{Call, Check, built::Piece};
use crate::{
    Rule,
    security::{follows_comparison, is_query, names_sql},
};

const SQL: &str = "This puts a value into the SQL text, so the value can change the query. Pass it separately: `db.Query(\"... WHERE id = $1\", id)`, or `?` for MySQL and SQLite.";
const SHELL: &str = "This builds a shell command from a value, so the value can run any command. Start the program itself: `exec.Command(\"git\", \"clone\", url)`.";
const TLS: &str = "This accepts any certificate, so anyone on the network can read and change the traffic. Add the certificate to `RootCAs` instead.";
const SHELLS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "/bin/sh",
    "/bin/bash",
    "/bin/zsh",
    "/usr/bin/env bash",
    "cmd",
    "cmd.exe",
    "powershell",
];

const FARTHEST_CONDITION: usize = 64;

impl Check<'_> {
    pub(super) fn check_commands(&mut self, id: Id) {
        if self.place.holds_test_code {
            return;
        }
        let Some(call) = self.call(id) else { return };
        match call.name {
            "Command" | "CommandContext" if call.package == "os/exec" => self.check_shell(&call),
            "Query" | "QueryContext" | "QueryRow" | "QueryRowContext" | "Exec" | "ExecContext"
            | "Prepare" | "PrepareContext" | "Queryx" | "QueryRowx" | "NamedExec" | "Raw"
                if call.target.is_some() && call.package.is_empty() =>
            {
                self.check_sql(&call);
            }
            _ => {}
        }
    }

    fn check_shell(&mut self, call: &Call) {
        let first = usize::from(call.name == "CommandContext");
        let Some([program, flag, script, ..]) = call.arguments.get(first..) else {
            return;
        };
        let is_shell = self
            .string(*program)
            .is_some_and(|name| SHELLS.contains(&name));
        let runs_text = self.string(*flag).is_some_and(|flag| {
            matches!(flag, "/c" | "/C") || flag.starts_with('-') && flag.ends_with('c')
        });
        if !is_shell || !runs_text {
            return;
        }
        let pieces = self.built_text(*script).unwrap_or_default();
        let is_open = pieces.iter().any(|piece| match piece {
            Piece::Value(value, verb) => self.is_open(*value, *verb),
            Piece::Text(_) => false,
        });
        if is_open {
            self.report(Rule::ShellInjection, *script, SHELL);
        }
    }

    fn check_sql(&mut self, call: &Call) {
        for &argument in call.arguments.iter().take(2) {
            let Some(pieces) = self.built_text(argument) else {
                continue;
            };
            if self.splices_a_value(&pieces) {
                self.report(Rule::SqlInjection, argument, SQL);
            }
            return;
        }
    }

    fn splices_a_value(&self, pieces: &[Piece]) -> bool {
        let texts: Vec<&str> = pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Text(text) => Some(*text),
                Piece::Value(..) => None,
            })
            .collect();
        if !is_query(texts.join("\n").as_bytes()) {
            return false;
        }
        let mut quotes = 0;
        pieces.windows(2).any(|pair| {
            let [Piece::Text(text), next] = pair else {
                return false;
            };
            quotes += text.matches('\'').count();
            let Piece::Value(value, verb) = next else {
                return false;
            };
            let is_value = quotes % 2 == 1 || follows_comparison(text.as_bytes());
            is_value && !names_sql(self.source_of(*value).as_bytes()) && self.is_open(*value, *verb)
        })
    }

    /// Reports `config.InsecureSkipVerify = true`, unless a setting asks for it.
    pub(super) fn check_tls_field(&mut self, id: Id, left: List, right: List) {
        let (&[left], &[right]) = (self.items(left), self.items(right)) else {
            return;
        };
        let Node::Selector { name, .. } = self.tree().node(left) else {
            return;
        };
        if self.text(name) == "InsecureSkipVerify" && self.name(right) == Some("true") {
            self.report_tls(id);
        }
    }

    pub(super) fn report_tls(&mut self, id: Id) {
        if !self.place.holds_test_code && !self.is_opted_in(id) {
            self.report(Rule::UnverifiedTls, id, TLS);
        }
    }

    /// Whether the nearest `if` or the name of the variable asks for this, such as
    /// `if options.Insecure` or `insecureClient = ...`.
    fn is_opted_in(&self, id: Id) -> bool {
        let tokens = &self.file.tokens()[..self.tree().first(id).index()];
        let words = tokens.iter().rev().take(FARTHEST_CONDITION);
        words
            .take_while(|token| token.kind != Kind::Func)
            .filter(|token| token.kind == Kind::Name)
            .any(|token| {
                let word = &self.source[token.start as usize..token.end as usize];
                let word = word.to_ascii_lowercase();
                word != "insecureskipverify"
                    && ["insecure", "skipverify", "skiptls"]
                        .iter()
                        .any(|part| word.contains(part))
            })
    }
}
