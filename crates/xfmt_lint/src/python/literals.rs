use crate::{
    Rule,
    code::{Code, word},
    fix::Edit,
};

use super::Analysis;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    hash: u64,
    token: u32,
}

impl Analysis<'_> {
    pub(super) fn note_key(&mut self, index: usize) {
        if !self.code(index + 1).is_any(b":,}") {
            return;
        }
        let code = self.code(index);
        let text = self.tokens[index].text(self.source);
        let hash = if code == Code::STRING {
            let is_plain = matches!(text.first(), Some(b'"' | b'\''));
            let content = text.get(1..text.len().saturating_sub(1));
            let hash = self.interner.hash(content.unwrap_or_default());
            if is_plain {
                hash
            } else {
                self.interner.hash(text).rotate_left(1)
            }
        } else if code == Code::NUMBER {
            self.interner.hash(text).rotate_left(2)
        } else if code.is_python_name() && self.code(index + 1).is(b':') {
            self.interner.hash(text).rotate_left(3)
        } else {
            return;
        };
        let token = u32::try_from(index).unwrap_or(u32::MAX);
        self.keys.push(Key { hash, token });
    }

    pub(super) fn report_duplicate_keys(&mut self, first: usize) {
        if self.keys.len() > first + 1 {
            self.keys[first..].sort_unstable();
            for index in first + 1..self.keys.len() {
                let key = self.keys[index];
                if key.hash == self.keys[index - 1].hash {
                    self.report_duplicate_key(key.token as usize);
                }
            }
        }
        self.keys.truncate(first);
    }

    fn report_duplicate_key(&mut self, index: usize) {
        let text = self.text(index);
        let message = if self.code(index + 1).is(b':') {
            format!("The key `{text}` appears twice, so the earlier value is lost. Delete one.")
        } else {
            format!("`{text}` appears twice in this set. Delete one.")
        };
        self.report(Rule::DuplicateKey, index, message);
    }

    pub(super) fn check_format_string(&mut self, index: usize, from: usize) {
        let mut has_plain = false;
        let mut end = index;
        while self.code(end).is_string() {
            if self.code(end) == Code::F_STRING_PIECE {
                return;
            }
            has_plain |= self.code(end) == Code::F_STRING_WITHOUT_PLACEHOLDERS;
            end += 1;
        }
        if !has_plain {
            return;
        }
        for string in index..end {
            if self.code(string) == Code::F_STRING_WITHOUT_PLACEHOLDERS {
                let is_statement = index == from && self.tokens[index].starts_line();
                let edits = if is_statement {
                    Vec::new()
                } else {
                    self.without_prefix(string).into_iter().collect()
                };
                self.report_with(
                    Rule::EmptyFString,
                    string,
                    "This f-string has no placeholders. Drop the `f`, or add the missing `{}`.",
                    edits,
                );
            }
        }
    }

    /// Turns an f-string without placeholders into a plain string.
    fn without_prefix(&self, index: usize) -> Option<Edit> {
        let text = self.text(index);
        let quote = text.find(['"', '\''])?;
        let (prefix, string) = text.split_at(quote);
        let plain = prefix.replace(['f', 'F'], "") + &string.replace("{{", "{").replace("}}", "}");
        let token = self.tokens[index];
        (!string.contains("\\N")).then(|| Edit::replace(token.start(), token.end(), plain))
    }

    pub(super) fn is_read_only_type(&self, from: usize, end: usize) -> bool {
        (from..end).any(|index| {
            matches!(
                self.code(index),
                word::ITERABLE
                    | word::SEQUENCE
                    | word::MAPPING
                    | word::COLLECTION
                    | word::CONTAINER
                    | word::ABSTRACT_SET
                    | word::FROZENSET
                    | word::TUPLE
                    | word::TYPING_TUPLE
            )
        })
    }

    pub(super) fn check_default(&mut self, from: usize, end: usize) {
        let first = self.code(from);
        let is_literal = first.is_any(b"[{") && self.brackets.close_of(from) + 1 == end;
        let mut callee = from;
        while self.code(callee + 1).is(b'.') {
            callee += 2;
        }
        let makes_mutable = matches!(
            self.code(callee),
            word::LIST
                | word::DICT
                | word::SET
                | word::BYTEARRAY
                | word::DEFAULTDICT
                | word::DEQUE
                | word::ORDERED_DICT
                | word::COUNTER
        );
        let is_call = makes_mutable
            && self.code(callee + 1).is(b'(')
            && self.brackets.close_of(callee + 1) + 1 == end;
        if is_literal || is_call {
            self.report(
                Rule::MutableDefault,
                from,
                "Every call shares this default. Default to `None` and create the value in the body.",
            );
        }
    }
}
