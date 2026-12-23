use std::collections::HashSet;

use crate::{
    Rule,
    code::{Code, word},
    placeholder::{braces, names, percents},
};

use super::Analysis;

const PLAIN: &str = "stays as it is written, because this is not an f-string. Put `f` in front.";
const LOGGERS: &[&str] = &["log", "logger", "logging"];

/// A name in the braces of a text that is not an f-string.
#[derive(Debug, Clone, Copy)]
pub(super) struct Splice {
    name: Code,
    string: usize,
}

struct Arguments {
    positional: usize,
    keywords: Vec<usize>,
    is_tuple: bool,
}

impl Analysis<'_> {
    /// Checks `"..." % (...)`.
    pub(super) fn check_percent(&mut self, index: usize, from: usize) {
        let open = index + 1;
        let value = self.code(open);
        let given = if value.is(b'(') {
            let is_operand = self.code(self.brackets.close_of(open) + 1).is_any(b".[(");
            match self.arguments(open) {
                Some(arguments) if arguments.is_tuple && !is_operand => arguments.positional,
                _ => return,
            }
        } else if value.is_python_name() || value == Code::NUMBER || value == Code::STRING {
            1
        } else {
            return;
        };
        let expected = self
            .text_before(index, from)
            .and_then(|text| percents(&text));
        let is_known = value.is(b'(') || expected == Some(0);
        if let Some(expected) = expected
            && expected != given
            && is_known
        {
            self.report_count(index, expected, given);
        }
    }

    /// Checks `"...".format(...)`.
    pub(super) fn check_format_call(&mut self, index: usize, from: usize) {
        if index < from + 2 {
            return;
        }
        let Some(text) = self.text_before(index - 1, from) else {
            return;
        };
        let (Some(fields), Some(arguments)) = (braces(&text), self.arguments(index + 1)) else {
            return;
        };
        let given = arguments.positional;
        let used = fields.positions.len();
        let needed = fields.positions.last().map_or(0, |last| last + 1);
        if needed > given || used < given {
            self.report_count(index, needed.min(used.max(needed)), given);
            return;
        }
        let is_missing = |name: &&&str| {
            let mut keywords = arguments.keywords.iter();
            !keywords.any(|&keyword| self.text(keyword) == **name)
        };
        if let Some(name) = fields.names.iter().find(is_missing) {
            let message =
                format!("The text has `{{{name}}}`, but `format` gets no `{name}`. Pass it.");
            self.report(Rule::FormatArguments, index, message);
        }
    }

    /// Checks `logger.info("...", ...)`.
    pub(super) fn check_log_call(&mut self, index: usize, from: usize) {
        let is_logger = index >= from + 2 && {
            let owner = self.text(index - 2).trim_matches('_');
            LOGGERS.iter().any(|name| owner.eq_ignore_ascii_case(name))
        };
        let open = index + 1;
        if !is_logger || self.code(open + 1) != Code::STRING {
            return;
        }
        let end = self.end_of_text(open + 1);
        if self.code(end).is(b')') {
            self.note_splices(open + 1);
            return;
        }
        if !self.code(end).is(b',') {
            return;
        }
        let Some(arguments) = self.arguments(open) else {
            return;
        };
        let given = arguments.positional.saturating_sub(1);
        let expected = self.text_before(end, from).and_then(|text| {
            let is_other_style = text.contains('{');
            percents(&text).filter(|_| !is_other_style)
        });
        if given > 0
            && let Some(expected) = expected
            && expected != given
        {
            self.report_count(open + 1, expected, given);
        }
    }

    fn report_count(&mut self, index: usize, expected: usize, given: usize) {
        let message = format!(
            "The text has {} but gets {}. Make them match.",
            counted(expected, "placeholder"),
            counted(given, "value")
        );
        self.report(Rule::FormatArguments, index, message);
    }

    fn end_of_text(&self, from: usize) -> usize {
        let mut end = from;
        while self.code(end).is_string() {
            end += 1;
            if self.code(end) == Code::PLACEHOLDER_OPEN {
                end = self.after(end);
            }
        }
        end
    }

    /// The plain text that ends before a token, joined from its parts.
    fn text_before(&self, end: usize, from: usize) -> Option<String> {
        let mut start = end;
        while start > from && self.code(start - 1).is_string() {
            start -= 1;
        }
        let mut joined = String::new();
        for index in start..end {
            joined.push_str(self.content(index)?);
        }
        (start < end).then_some(joined)
    }

    /// The text between the quotes of a string that is not an f-string.
    fn content(&self, index: usize) -> Option<&str> {
        let text = self.text(index);
        let quoted = &text[text.find(['"', '\''])?..];
        let quote = if quoted.starts_with("\"\"\"") || quoted.starts_with("'''") {
            3
        } else {
            1
        };
        let content = quoted.get(quote..quoted.len().checked_sub(quote)?)?;
        (self.code(index) == Code::STRING && !content.contains("\\N{")).then_some(content)
    }

    fn arguments(&self, open: usize) -> Option<Arguments> {
        let close = self.brackets.close_of(open);
        let mut found = Arguments {
            positional: 0,
            keywords: Vec::new(),
            is_tuple: false,
        };
        if self.brackets.holds_comprehension(open) {
            return None;
        }
        let mut starts_argument = true;
        let mut at = open + 1;
        while at < close {
            let code = self.code(at);
            if starts_argument {
                if code.is(b'*') {
                    return None;
                }
                if self.code(at + 1).is(b'=') {
                    found.keywords.push(at);
                } else {
                    found.positional += 1;
                }
            }
            starts_argument = code.is(b',');
            found.is_tuple |= starts_argument;
            if code == word::LAMBDA {
                return None;
            }
            at = self.after(at);
        }
        Some(found)
    }

    /// Notes the names in braces in a text that is printed, logged or raised as it is.
    pub(super) fn note_splices(&mut self, first: usize) {
        let end = self.end_of_text(first);
        if !self.code(end).is_any(b"),") {
            return;
        }
        for string in first..end {
            if self.code(string) != Code::STRING {
                continue;
            }
            let text = self.tokens[string].text(self.source);
            if memchr::memchr(b'{', text).is_none() {
                continue;
            }
            let text = std::str::from_utf8(text).unwrap_or_default();
            for name in names(text, "{") {
                let name = self.interner.intern(name.as_bytes());
                self.splices.push(Splice { name, string });
            }
        }
    }

    /// Reports the noted texts whose names all exist in the file.
    pub(super) fn report_splices(&mut self) {
        if self.splices.is_empty() {
            return;
        }
        let bindings = self.names.bindings.iter();
        let bound: HashSet<Code> = bindings.map(|binding| binding.code).collect();
        let splices = std::mem::take(self.splices);
        for splices in splices.chunk_by(|left, right| left.string == right.string) {
            if splices.iter().all(|splice| bound.contains(&splice.name)) {
                let text = self.text(splices[0].string);
                let name = names(text, "{").first().copied().unwrap_or_default();
                let message = format!("`{{{name}}}` {PLAIN}");
                self.report(Rule::MissingInterpolation, splices[0].string, message);
            }
        }
    }
}

fn counted(count: usize, noun: &str) -> String {
    match count {
        0 => format!("no {noun}s"),
        1 => format!("1 {noun}"),
        _ => format!("{count} {noun}s"),
    }
}
