use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{
    Scan,
    shell::{NODE, is_command},
};

impl Scan<'_> {
    /// Checks a call with `{ shell: true }`, which puts the program and its arguments together as
    /// one line for the shell.
    pub(super) fn check_shell_option(&mut self, index: usize) {
        if !self.code(index + 1).is(b':') || self.code(index + 2) != word::LOWER_TRUE {
            return;
        }
        let Some(options) = self.enclosing(index) else {
            return;
        };
        let Some(call) = self.enclosing(options) else {
            return;
        };
        let before = self.arguments(call).into_iter();
        let mut before = before
            .map(|argument| argument.value)
            .take_while(|value| value.end <= options);
        let Some(command) = before.next() else {
            return;
        };
        let at = command.start;
        let is_open = self.is_open_command(command)
            || before.next().is_some_and(|list| self.is_open_list(&list));
        if is_open {
            self.report(Rule::ShellInjection, at, NODE);
        }
    }

    /// Whether the program is a value. A helper that is given a whole command runs what its caller
    /// chose.
    fn is_open_command(&self, command: Range<usize>) -> bool {
        if let Some(text) = self.built_text(command.clone()) {
            return self.runs_open_value(&text);
        }
        let value = self.bytes(&command);
        let is_name = command.len() == 1 && self.code(command.start).is_word();
        is_name && !is_command(&self.source[value.clone()]) && self.is_open(&value, command.start)
    }

    fn is_open_list(&self, list: &Range<usize>) -> bool {
        let is_name = list.len() == 1 && self.code(list.start).is_word();
        let list = if is_name {
            let name = self.text(list.start);
            self.assigned(list.start, name)
        } else {
            Some(list.clone())
        };
        let Some(list) = list else {
            return true;
        };
        if !self.code(list.start).is(b'[') {
            let text = self.source[self.bytes(&list)].to_ascii_lowercase();
            let is_quoted = [&b"quote"[..], b"escape"]
                .iter()
                .any(|part| memmem::find(&text, part).is_some());
            return !is_quoted && self.code(list.start) != Code::STRING;
        }
        self.arguments(list.start)
            .iter()
            .any(|item| self.is_open_item(&item.value))
    }

    fn is_open_item(&self, item: &Range<usize>) -> bool {
        match self.built_text(item.clone()) {
            Some(text) => self.has_open_value(&text),
            None => self.is_open(&self.bytes(item), item.start),
        }
    }
}
