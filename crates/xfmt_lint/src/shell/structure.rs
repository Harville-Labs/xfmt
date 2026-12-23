use std::collections::HashMap;

use super::{Code, Command, Form, Link, Place};
use crate::{Finding, Rule};

const UNREACHABLE: &str = "This never runs, because the command before it leaves. Delete it.";
const DUPLICATE: &str = "An earlier branch already has this pattern, so this one never runs.";
const BACKSLASHES: &str =
    "Without `-r`, `read` drops the backslashes in each line. Write `read -r`.";

pub(super) fn check(code: &Code, findings: &mut Vec<Finding>) {
    let mut leaves: HashMap<usize, usize> = HashMap::new();
    let mut patterns: HashMap<(usize, &[u8]), ()> = HashMap::new();
    let can_match_again = memchr::memmem::find(code.source, b";;&").is_some();
    for command in code.commands {
        if let Some(statement) = leaves.get(&command.block)
            && command.statement > *statement
        {
            leaves.remove(&command.block);
            findings.push(Finding::new(Rule::Unreachable, command.start, UNREACHABLE));
        }
        if leaves_block(code, command) {
            leaves.insert(command.block, command.statement);
        }
        if command.form == Form::Pattern && !can_match_again {
            for word in &code.words[command.words.clone()] {
                let key = (command.block, code.text(word));
                if patterns.insert(key, ()).is_some() {
                    findings.push(Finding::new(Rule::DuplicateCase, word.start, DUPLICATE));
                }
            }
        }
        if command.place == Place::Loop && reads_raw_lines(code, command) {
            findings.push(Finding::new(Rule::RawRead, command.start, BACKSLASHES));
        }
    }
}

fn leaves_block(code: &Code, command: &Command) -> bool {
    matches!(code.name(command), b"exit" | b"return")
        && command.before == Link::None
        && command.after == Link::None
        && command.place == Place::Body
}

fn reads_raw_lines(code: &Code, command: &Command) -> bool {
    code.name(command) == b"read"
        && !code.arguments(command).iter().any(|word| {
            let text = code.text(word);
            text.starts_with(b"-") && text.contains(&b'r')
        })
}
