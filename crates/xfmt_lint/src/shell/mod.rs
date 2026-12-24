//! Checks scripts for `sh` and Bash.

mod command;
mod dialect;
mod downloads;
mod evaluate;
mod ignored;
mod names;
mod quoting;
mod status;
mod structure;
mod tools;
mod values;

use std::path::Path;

use xfmt_format::shell::{Kind as TokenKind, Script};
use xfmt_syntax::{Kind, Span};

pub(crate) use ignored::Failures;

use crate::{
    Finding,
    place::Place as FilePlace,
    shell::{
        command::{Command, Commands, Form, Link, Place, Word},
        names::Names,
    },
};

#[derive(Default)]
pub(crate) struct Shell {
    script: Script,
    commands: Commands,
    pub(crate) comments: Vec<Span>,
}

impl Shell {
    /// Reads a script and collects its comments, or returns `false` if xfmt can't read it.
    pub(crate) fn read(&mut self, source: &[u8]) -> bool {
        self.comments.clear();
        if self.script.read(source).is_err() {
            return false;
        }
        let tokens = self.script.tokens.iter().chain(&self.script.quoted);
        let comments = tokens.filter(|token| token.kind == TokenKind::Comment);
        self.comments.extend(comments.map(|token| Span {
            kind: Kind::LineComment,
            start: token.start(),
            end: token.end(),
        }));
        self.comments.sort_by_key(|span| span.start);
        true
    }

    /// Splits a script into its commands, or returns nothing if xfmt can't read it.
    pub(crate) fn split<'a>(&mut self, source: &'a [u8]) -> Option<Vec<Step<'a>>> {
        self.script.read(source).ok()?;
        self.commands.read(&self.script);
        let code = Code {
            source,
            commands: &self.commands.list,
            words: &self.commands.words,
            ends: &self.commands.ends,
        };
        let steps = code.commands.iter().map(|command| {
            let words = &code.words[command.words.clone()];
            let arguments = code.arguments(command).into_iter();
            Step {
                is_simple: command.form == Form::Simple && !words.iter().any(|word| word.is_target),
                words: arguments
                    .map(|word| &source[word.start..word.end])
                    .collect(),
            }
        });
        Some(steps.collect())
    }

    /// Tells how the script that `read` or `split` has read treats failures. A container image has
    /// no system packages to protect.
    pub(crate) fn failures(&mut self, source: &[u8], in_image: bool) -> Failures {
        self.commands.read(&self.script);
        let code = Code {
            source,
            commands: &self.commands.list,
            words: &self.commands.words,
            ends: &self.commands.ends,
        };
        ignored::read(&code, in_image)
    }

    /// Checks the script that `read` has read.
    pub(crate) fn check(&mut self, path: &Path, source: &[u8], findings: &mut Vec<Finding>) {
        self.commands.read(&self.script);
        let code = Code {
            source,
            commands: &self.commands.list,
            words: &self.commands.words,
            ends: &self.commands.ends,
        };
        let names = Names::read(&code);
        names::check(&code, &names, findings);
        quoting::check(&code, &names, findings);
        status::check(&code, findings);
        values::check(&code, &names, findings);
        structure::check(&code, findings);
        dialect::check(&code, &self.script, findings);
        if !FilePlace::of(path).holds_test_code {
            evaluate::check(&code, &names, findings);
        }
        let ignored = ignored::read(&code, false).ignored.into_iter();
        findings.extend(ignored.map(|found| Finding::new(found.rule, found.offset, found.message)));
    }
}

/// One command of a script, for the checks of a file that holds scripts.
pub(crate) struct Step<'a> {
    /// The name and what it gets.
    pub(crate) words: Vec<&'a [u8]>,
    /// Whether it is a plain command without redirections.
    pub(crate) is_simple: bool,
}

/// A script and its commands, in the order of the source.
struct Code<'a> {
    source: &'a [u8],
    commands: &'a [Command],
    words: &'a [Word],
    /// The last statement of each block.
    ends: &'a [usize],
}

impl<'a> Code<'a> {
    fn text(&self, word: &Word) -> &'a [u8] {
        &self.source[word.start..word.end]
    }

    /// Returns what a command gets, without its redirections and the assignments before its name.
    fn arguments(&self, command: &Command) -> Vec<&'a Word> {
        let words = &self.words[command.words.clone()];
        let mut words: Vec<_> = words.iter().filter(|word| !word.is_target).collect();
        let first = words
            .iter()
            .position(|word| assigned(self.text(word)).is_none());
        words.drain(..first.unwrap_or(words.len()));
        words
    }

    /// Returns the name of a simple command.
    fn name(&self, command: &Command) -> &'a [u8] {
        let words = &self.words[command.words.clone()];
        let name = words
            .iter()
            .map(|word| (word, self.text(word)))
            .find(|(word, text)| !word.is_target && assigned(text).is_none());
        match name {
            Some((_, text)) if command.form == Form::Simple => text,
            _ => b"",
        }
    }

    /// Whether a script stops when a command fails.
    fn stops_on_failure(&self) -> bool {
        let first_line = self.source.split(|&byte| byte == b'\n').next();
        let first_line = first_line.unwrap_or_default();
        let is_flag = |text: &[u8]| {
            text.starts_with(b"-") && !text.starts_with(b"--") && text.contains(&b'e')
        };
        let in_shebang = first_line.starts_with(b"#!")
            && first_line.split(|&byte| byte == b' ').skip(1).any(is_flag);
        in_shebang
            || self.commands.iter().any(|command| {
                self.name(command) == b"set"
                    && self.words[command.words.clone()]
                        .iter()
                        .map(|word| self.text(word))
                        .any(|text| is_flag(text) || text == b"errexit")
            })
    }
}

fn base_name(program: &[u8]) -> &[u8] {
    program
        .rsplit(|&byte| byte == b'/')
        .next()
        .unwrap_or(program)
}

/// Splits `name=value`, `name+=value` or `name[index]=value`.
fn assigned(word: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = name_length(word);
    if length == 0 {
        return None;
    }
    let (name, mut rest) = word.split_at(length);
    if rest.starts_with(b"[") {
        rest = &rest[memchr::memchr(b']', rest)? + 1..];
    }
    let rest = rest.strip_prefix(b"+").unwrap_or(rest);
    Some((name, rest.strip_prefix(b"=")?))
}

fn name_length(text: &[u8]) -> usize {
    if text.first().is_some_and(u8::is_ascii_digit) {
        return 0;
    }
    text.iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
        .count()
}
