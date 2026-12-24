use std::ops::Range;

use crate::code::{Code, word};

use super::{LONGEST_CALL, Language, Scan, pieces::Piece};

const FARTHEST_ASSIGNMENT: usize = 1024;
const LONGEST_PARAMETERS: usize = 128;
pub(super) const MOST_RESOLVED: usize = 16;

/// Parts of a function name that say it makes text safe to embed.
const MAKES_SAFE: &[&str] = &["escape", "quote", "sanit", "encode", "purify"];
const RETURNS_NUMBER: &[&str] = &[
    "int",
    "float",
    "len",
    "number",
    "parseint",
    "parsefloat",
    "round",
    "getpid",
    "uuid4",
];
const FIXED: &[&[u8]] = &[
    b"sys.executable",
    b"process.pid",
    b"process.execPath",
    b"__file__",
    b"__dirname",
];

impl Scan<'_> {
    /// Reads an argument as text with values between it, looking up a name in the lines above.
    /// Returns where the text was written along with its pieces.
    pub(super) fn built_text(&self, argument: Range<usize>) -> Option<Built> {
        let name = argument.start + usize::from(self.code(argument.start).is(b'&'));
        let (origin, expression) = if name + 1 == argument.end && self.code(name).is_word() {
            self.assignment(name, self.text(name))?
        } else {
            (argument.start, argument)
        };
        let pieces = self.pieces(expression)?;
        Some(Built { pieces, origin })
    }

    /// Whether a text holds a value that could be anything.
    pub(super) fn has_open_value(&self, text: &Built) -> bool {
        text.pieces
            .iter()
            .take(MOST_RESOLVED)
            .any(|piece| match piece {
                Piece::Value(value) => self.is_open(value, text.origin),
                Piece::Text(_) => false,
            })
    }

    /// Whether a spliced value could be anything, seen from the token at `before`.
    pub(super) fn is_open(&self, value: &Range<usize>, before: usize) -> bool {
        let text = self.source[value.clone()].trim_ascii();
        if is_fixed(text) {
            return false;
        }
        if !is_name(text) {
            return true;
        }
        match self.binding(before, text) {
            Some(Binding::Assigned { value, .. }) => !is_fixed(&self.source[self.bytes(&value)]),
            Some(Binding::LoopsOver(tokens)) => !tokens.clone().all(|index| {
                let code = self.code(index);
                code == Code::STRING || code == Code::NUMBER || code.is_any(b"()[],")
            }),
            None => true,
        }
    }

    pub(super) fn assigned(&self, before: usize, name: &[u8]) -> Option<Range<usize>> {
        self.assignment(before, name).map(|(_, value)| value)
    }

    /// Where a name was last set above, and the value it was set to.
    fn assignment(&self, before: usize, name: &[u8]) -> Option<(usize, Range<usize>)> {
        match self.binding(before, name)? {
            Binding::Assigned { at, value } => Some((at, value)),
            Binding::LoopsOver(_) => None,
        }
    }

    /// The nearest binding of a name above, in the same function or the code around it.
    fn binding(&self, before: usize, name: &[u8]) -> Option<Binding> {
        let first = before.saturating_sub(FARTHEST_ASSIGNMENT);
        let mut depth = 0usize;
        let mut scope = usize::MAX;
        let mut indent = self.line_indent(before);
        for index in (first..before).rev() {
            let code = self.code(index);
            if self.language == Language::Python {
                if matches!(code, word::DEF | word::CLASS) && self.line_indent(index) < indent {
                    indent = self.line_indent(index);
                    scope = indent;
                    if self.has_parameter(index, name) {
                        return None;
                    }
                }
            } else if code.is(b'}') {
                depth += 1;
            } else if code.is(b'{') {
                depth = depth.saturating_sub(1);
            } else if depth == 0
                && matches!(code, word::FN | word::FUNCTION | Code::ARROW)
                && self.has_parameter(index, name)
            {
                return None;
            }
            if depth > 0 || !code.is_word() || self.text(index) != name {
                continue;
            }
            if let Some(binding) = self.binding_at(index)
                && (scope == usize::MAX || self.line_indent(index) <= scope)
            {
                return Some(binding);
            }
        }
        None
    }

    fn binding_at(&self, index: usize) -> Option<Binding> {
        let previous = self.previous(index);
        let next = self.code(index + 1);
        let is_declared = matches!(previous, word::LET | word::VAR | word::CONST | word::MUT);
        let is_loop =
            (previous == word::FOR && next == word::IN) || (is_declared && next == word::OF);
        if is_loop {
            return Some(Binding::LoopsOver(self.until_line_end(index + 2)));
        }
        if !is_declared && !self.tokens[index].starts_line() {
            return None;
        }
        let equals = if next.is(b':') {
            (index + 2..index + 10).find(|&at| self.code(at).is(b'='))?
        } else {
            index + 1
        };
        let is_set = self.code(equals).is(b'=') || self.code(equals) == Code::UPDATE;
        is_set.then(|| Binding::Assigned {
            at: index,
            value: self.until_line_end(equals + 1),
        })
    }

    /// Whether the function that starts here, or has its arrow here, takes this parameter.
    fn has_parameter(&self, index: usize, name: &[u8]) -> bool {
        let parameters = if self.code(index) == Code::ARROW {
            let first = index.saturating_sub(LONGEST_PARAMETERS);
            let start = (first..index).rev().find(|&at| {
                let code = self.code(at);
                code.is_any(b"(;{") || (at + 1 < index && !self.previous(index).is(b')'))
            });
            start.unwrap_or(first)..index
        } else {
            let last = index + LONGEST_PARAMETERS;
            let end = (index..last).find(|&at| self.code(at).is_any(b"){"));
            index..end.unwrap_or(last).min(self.tokens.len())
        };
        parameters.clone().any(|at| self.text(at) == name)
    }

    /// The indentation of the line that holds a token.
    pub(super) fn line_indent(&self, index: usize) -> usize {
        let first = index.saturating_sub(LONGEST_PARAMETERS);
        (first..=index)
            .rev()
            .find(|&at| self.tokens[at].starts_line())
            .map_or(0, |at| self.tokens[at].indent(self.source))
    }

    /// Whether the statement only runs when a condition holds.
    pub(super) fn is_conditional(&self, index: usize) -> bool {
        let is_branch =
            |code: Code| matches!(code, word::IF | word::ELIF | word::ELSE | word::CASE);
        let first = index.saturating_sub(FARTHEST_ASSIGNMENT);
        if self.language == Language::Python {
            let mut indent = self.line_indent(index);
            return (first..index)
                .rev()
                .filter(|&at| self.tokens[at].starts_line())
                .find(|&at| {
                    let own = self.tokens[at].indent(self.source);
                    let is_header = own < indent;
                    let ends_header = is_header && self.code(at).is(b')');
                    if ends_header {
                        indent = own + 1;
                    }
                    is_header && !ends_header
                })
                .is_some_and(|header| is_branch(self.code(header)));
        }
        let mut depth = 0usize;
        for at in (first..index).rev() {
            let code = self.code(at);
            if code.closes() {
                depth += 1;
            } else if code.opens() && depth > 0 {
                depth -= 1;
            } else if depth == 0 && is_branch(code) {
                return true;
            } else if code.is(b'{') {
                let start = (at.saturating_sub(LONGEST_PARAMETERS)..at)
                    .rev()
                    .find(|&start| self.code(start).is_any(b";{}"));
                return (start.unwrap_or(at.saturating_sub(LONGEST_PARAMETERS))..at)
                    .any(|header| is_branch(self.code(header)));
            }
        }
        false
    }

    fn until_line_end(&self, from: usize) -> Range<usize> {
        let mut depth = 0usize;
        let mut at = from;
        while let Some(token) = self.tokens.get(at)
            && at - from < LONGEST_CALL
        {
            let code = token.code();
            let is_continued = code.is_any(b"+.?:") || self.previous(at).is_any(b"+?:=");
            let ends_line = token.starts_line() && at > from && !is_continued;
            if depth == 0 && (ends_line || code.is_any(b";") || code.closes()) {
                break;
            }
            let ends_loop = self.language == Language::Python && code.is(b':') && depth == 0;
            if ends_loop {
                break;
            }
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth -= 1;
            }
            at += 1;
        }
        from..at
    }
}

/// A text that the code puts together, and the token where it does so.
pub(super) struct Built {
    pub(super) pieces: Vec<Piece>,
    pub(super) origin: usize,
}

enum Binding {
    Assigned { at: usize, value: Range<usize> },
    LoopsOver(Range<usize>),
}

fn is_name(text: &[u8]) -> bool {
    !text.is_empty()
        && text
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

/// Whether an expression is a constant, a number, or the result of making a value safe.
fn is_fixed(text: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(text) else {
        return false;
    };
    let text = text.trim();
    let is_number = !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'_'));
    if is_number || FIXED.contains(&text.as_bytes()) || picks_literal(text) {
        return true;
    }
    if let Some(open) = text.find('(') {
        let name = text[..open].rsplit(['.', ':', ' ']).next();
        let name = name.unwrap_or_default().to_ascii_lowercase();
        let is_path = text[..open]
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':'));
        return is_path
            && text.ends_with(')')
            && (MAKES_SAFE.iter().any(|part| name.contains(part))
                || RETURNS_NUMBER.contains(&name.as_str())
                || text.starts_with("shlex.join("));
    }
    let last = text.rsplit(['.', ':']).next().unwrap_or_default();
    let is_path = text
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':'));
    is_path
        && last.bytes().any(|byte| byte.is_ascii_uppercase())
        && !last.bytes().any(|byte| byte.is_ascii_lowercase())
}

/// Whether an expression is a choice between plain strings, such as `"-v" if verbose else ""`.
fn picks_literal(text: &str) -> bool {
    let is_literal = |part: &str| {
        let part = part.trim();
        let quote = part.chars().next().filter(|first| "\"'`".contains(*first));
        quote.is_some_and(|quote| {
            part.len() > 1
                && part.ends_with(quote)
                && !part[1..part.len() - 1].contains([quote, '$', '{'])
        })
    };
    if let Some((first, rest)) = text.split_once(" if ")
        && let Some((_, last)) = rest.rsplit_once(" else ")
    {
        return is_literal(first) && is_literal(last);
    }
    if let Some((_, rest)) = text.split_once('?')
        && let Some((first, last)) = rest.rsplit_once(':')
    {
        return is_literal(first) && is_literal(last);
    }
    is_literal(text)
}
