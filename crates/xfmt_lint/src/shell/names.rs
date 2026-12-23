use std::collections::HashMap;

use super::{Code, Command, Form, assigned, name_length};
use crate::{Finding, Rule};

const UNUSED: &str = "Nothing reads this variable. Delete it, or use it.";
const DECLARATIONS: &[&[u8]] = &[b"local", b"declare", b"typeset"];
const SETTERS: &[&[u8]] = &[
    b"read",
    b"mapfile",
    b"readarray",
    b"getopts",
    b"printf",
    b"unset",
];

#[derive(Debug, Clone, Copy, Default)]
struct Name {
    /// How often it is declared or assigned.
    writes: usize,
    /// Where it first gets a value.
    first_value: Option<usize>,
    is_local: bool,
    /// Programs or other names can read it.
    is_shared: bool,
    /// Something other than the script's own fixed texts and numbers can set it.
    is_open: bool,
    can_be_empty: bool,
    is_array: bool,
}

/// The variables of a script.
pub(super) struct Names<'a> {
    list: HashMap<&'a [u8], Name>,
    /// Text that runs as code can read and write any name.
    runs_text: bool,
    reads_files: bool,
}

impl<'a> Names<'a> {
    pub(super) fn read(code: &Code<'a>) -> Self {
        let mut names = Self {
            list: HashMap::new(),
            runs_text: names_a_variable_indirectly(code.source),
            reads_files: false,
        };
        for command in code.commands {
            names.command(code, command);
        }
        names
    }

    fn command(&mut self, code: &Code<'a>, command: &Command) {
        let words = &code.words[command.words.clone()];
        if command.form == Form::Loop
            && let Some((name, list)) = words.split_first()
        {
            let is_fixed = !list.is_empty() && list.iter().all(|word| is_fixed(code.text(word)));
            self.set(code.text(name), !is_fixed, false);
        }
        if command.form != Form::Simple {
            return;
        }
        let name = code.name(command);
        self.runs_text |= name == b"eval";
        self.reads_files |= matches!(name, b"." | b"source");
        if SETTERS.contains(&name) {
            for word in words {
                let text = code.text(word);
                self.set(&text[..name_length(text)], true, true);
            }
        }
        let is_local = DECLARATIONS.contains(&name);
        if !(is_local || name.is_empty() || matches!(name, b"export" | b"readonly")) {
            return;
        }
        let is_shared = name == b"export"
            || words.iter().any(|word| {
                let text = code.text(word);
                text.starts_with(b"-") && text.iter().any(|flag| matches!(flag, b'n' | b'x' | b'g'))
            });
        for word in words.iter().filter(|word| !word.is_target) {
            let text = code.text(word);
            let (assigned, value) = assigned(text).unwrap_or((text, b""));
            let is_name = name_length(assigned) == assigned.len() && !assigned.is_empty();
            if !is_name || text == name {
                continue;
            }
            let is_empty = matches!(value, b"" | b"\"\"" | b"''");
            let known = self.set(assigned, !is_fixed(value), is_empty);
            known.writes += 1;
            known.is_local |= is_local;
            known.is_shared |= is_shared;
            known.is_array |= value.starts_with(b"(");
            if !is_empty {
                known.first_value.get_or_insert(word.start);
            }
        }
    }

    fn set(&mut self, name: &'a [u8], is_open: bool, can_be_empty: bool) -> &mut Name {
        let known = self.list.entry(name).or_default();
        known.is_open |= is_open;
        known.can_be_empty |= can_be_empty;
        known
    }

    /// Whether every value of a variable is a fixed text without spaces and patterns, or a number.
    pub(super) fn is_one_word(&self, name: &[u8]) -> bool {
        self.list.get(name).is_some_and(|name| !name.is_open)
    }

    /// Whether the script fills an array with this name, rather than a text that splits on purpose.
    pub(super) fn is_array(&self, name: &[u8]) -> bool {
        self.list.get(name).is_some_and(|name| name.is_array)
    }

    pub(super) fn is_never_empty(&self, name: &[u8]) -> bool {
        self.is_one_word(name) && self.list.get(name).is_some_and(|name| !name.can_be_empty)
    }
}

/// Whether a script has a `${!name}`, which reads the variable that another one names.
fn names_a_variable_indirectly(source: &[u8]) -> bool {
    memchr::memmem::find_iter(source, b"${!").any(|at| {
        let rest = &source[at + 3..];
        !matches!(rest.get(name_length(rest)), None | Some(b'['))
    })
}

/// Whether a value can only be one word that isn't a pattern.
fn is_fixed(value: &[u8]) -> bool {
    let value = match value {
        [b'"', inner @ .., b'"'] | [b'\'', inner @ .., b'\''] => inner,
        _ => value,
    };
    let is_number = matches!(value, b"$#" | b"$?" | b"$$" | b"$!")
        || (value.starts_with(b"$((") && value.ends_with(b"))"))
        || (value.starts_with(b"${#") && !value.contains(&b'['));
    let is_plain = |byte: &u8| {
        byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'_' | b'-' | b'.' | b'/' | b':' | b'=' | b',' | b'+' | b'@' | b'%'
            )
    };
    let value = value.strip_suffix(b"$$").unwrap_or(value);
    is_number || value.iter().all(is_plain)
}

/// Reports variables that a script sets and never mentions again.
pub(super) fn check(code: &Code, names: &Names, findings: &mut Vec<Finding>) {
    let is_complete = code.source.starts_with(b"#!") && !names.reads_files;
    let mut unread: HashMap<&[u8], (usize, usize)> = names
        .list
        .iter()
        .filter(|(name, known)| {
            let is_ordinary = name.iter().any(u8::is_ascii_lowercase)
                && !name.starts_with(b"_")
                && !name.ends_with(b"_proxy");
            is_ordinary && !known.is_shared && !names.runs_text && (known.is_local || is_complete)
        })
        .filter_map(|(name, known)| Some((*name, (known.writes, known.first_value?))))
        .collect();
    if unread.is_empty() {
        return;
    }
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    for word in code.source.split(|byte| !is_name(byte)) {
        if let Some((writes, _)) = unread.get_mut(word) {
            if *writes == 0 {
                unread.remove(word);
            } else {
                *writes -= 1;
            }
        }
    }
    let unused = unread.values();
    findings.extend(
        unused.map(|(_, first_value)| Finding::new(Rule::UnusedVariable, *first_value, UNUSED)),
    );
}
