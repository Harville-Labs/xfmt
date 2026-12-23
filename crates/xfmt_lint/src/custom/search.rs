//! Finds code that matches a pattern. How often it looks at a token depends on the length of the
//! pattern, but not on the length of the file or on how deep its brackets are.

use xfmt_syntax::{Grammar, Syntax};

use super::{
    pattern::{Pattern, Piece, Segment, Sequence, Texts},
    quoted::Quoted,
};
use crate::{
    code::{Code, word},
    token::Token,
};

const UNPAIRED: u32 = u32::MAX;

/// The tokens of a file, and which brackets belong together.
pub(super) struct Text<'a> {
    source: &'a [u8],
    tokens: &'a [Token],
    partners: Vec<u32>,
    /// Whether strings next to each other are one string.
    joins_strings: bool,
}

/// The line that a match starts on.
struct Line {
    first: usize,
    indent: Option<usize>,
}

impl<'a> Text<'a> {
    pub(super) fn new(syntax: &Syntax, source: &'a [u8], tokens: &'a [Token]) -> Self {
        let mut partners = vec![UNPAIRED; tokens.len()];
        let mut open: Vec<usize> = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            let code = token.code();
            if code.opens() {
                open.push(index);
            } else if code.closes()
                && let Some(start) = open.pop_if(|start| closes(tokens[*start].code(), code))
            {
                partners[start] = narrow(index);
                partners[index] = narrow(start);
            }
        }
        Self {
            source,
            tokens,
            partners,
            joins_strings: matches!(syntax.grammar, Grammar::Python | Grammar::C),
        }
    }

    /// Hands over where each match starts. If the pattern starts with a name, `first` is its code.
    pub(super) fn find(
        &self,
        pattern: &Pattern,
        first: Option<Code>,
        mut found: impl FnMut(usize),
    ) {
        let mut line = Line {
            first: 0,
            indent: None,
        };
        let has_gap = pattern.sequence.segments.len() > 1;
        let mut searched = vec![0];
        for (index, token) in self.tokens.iter().enumerate() {
            let code = token.code();
            let is_bracket = has_gap && self.partners[index] != UNPAIRED;
            if has_gap && token.starts_line() {
                line = Line {
                    first: index,
                    indent: None,
                };
            }
            if is_bracket && code.closes() {
                searched.pop();
            }
            if first.is_none_or(|first| first == code)
                && let Some(searched) = searched.last_mut()
                && self.starts(pattern, index)
                && self.match_statement(&pattern.sequence, index, &mut line, searched)
            {
                found(token.start());
            }
            if is_bracket && code.opens() {
                searched.push(0);
            }
        }
    }

    fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    fn text(&self, index: usize) -> &'a [u8] {
        self.tokens[index].text(self.source)
    }

    /// Whether the token can start a match, as far as the code before it is concerned.
    fn starts(&self, pattern: &Pattern, index: usize) -> bool {
        let Some(before) = index.checked_sub(1).filter(|_| pattern.calls_name) else {
            return true;
        };
        let code = self.code(before);
        let is_range = || before > 0 && self.code(before - 1).is(b'.');
        let is_method = code.is(b'.') && !is_range() || self.text(before) == b"->";
        let is_definition = matches!(
            code,
            word::DEF | word::FN | word::FUN | word::FUNC | word::FUNCTION
        );
        !is_method && !is_definition
    }

    /// Matches a pattern whose `...` outside brackets stay in one statement. `searched` is how far
    /// earlier matches between the same brackets have looked for what comes after a `...`: if they
    /// didn't find it, or did, starting again before that place finds nothing new.
    fn match_statement(
        &self,
        sequence: &Sequence,
        start: usize,
        line: &mut Line,
        searched: &mut usize,
    ) -> bool {
        let Some((first, rest)) = sequence.segments.split_first() else {
            return false;
        };
        if !rest.is_empty() && start < *searched {
            return false;
        }
        let Some(mut at) = self.match_segment(first, start, self.tokens.len()) else {
            return false;
        };
        for segment in rest {
            loop {
                if self.ends_statement(at, line) {
                    *searched = at;
                    return false;
                }
                if let Some(end) = self.match_segment(segment, at, self.tokens.len()) {
                    at = end;
                    break;
                }
                at = self.next(at);
            }
            *searched = at;
        }
        true
    }

    /// Whether a statement ends before a token: after a `;`, with the brackets around it, or on a
    /// line that isn't indented further than the one it starts on.
    fn ends_statement(&self, at: usize, line: &mut Line) -> bool {
        let Some(token) = self.tokens.get(at) else {
            return true;
        };
        let code = token.code();
        if code.is(b';') || (code.closes() && self.partners[at] != UNPAIRED) {
            return true;
        }
        token.starts_line() && at > line.first && {
            let first = self.tokens[line.first];
            let indent = *line.indent.get_or_insert_with(|| first.indent(self.source));
            token.indent(self.source) <= indent
        }
    }

    /// The token after this one, or after the brackets that it opens.
    fn next(&self, at: usize) -> usize {
        let is_open = self.partners[at] != UNPAIRED && self.code(at).opens();
        1 + if is_open {
            self.partners[at] as usize
        } else {
            at
        }
    }

    /// Matches everything between two brackets.
    fn match_group(&self, sequence: &Sequence, start: usize, close: usize) -> bool {
        let has_comma = close > start && self.code(close - 1).is(b',');
        let end = close - usize::from(has_comma);
        let Some(last) = sequence.segments.len().checked_sub(1) else {
            return sequence.is_open_before || start == end;
        };
        let mut from = start;
        for (index, segment) in sequence.segments.iter().enumerate() {
            let is_fixed = index == 0 && !sequence.is_open_before;
            let has_to_end = index == last && !sequence.is_open_after;
            let mut at = from;
            let matched = loop {
                let starts_member = at == start || self.code(at - 1).is(b',');
                let matched = (starts_member || !segment.starts_member)
                    .then(|| self.match_segment(segment, at, end))
                    .flatten();
                let ends_member = |at: usize| at == end || self.code(at).is(b',');
                let matched = matched.filter(|&after| {
                    (after == end || !has_to_end) && (ends_member(after) || !segment.ends_member)
                });
                if matched.is_some() || is_fixed || at >= end {
                    break matched;
                }
                at = self.next(at);
            };
            let Some(after) = matched else {
                return false;
            };
            from = after;
        }
        true
    }

    /// Returns the token after a segment that starts at a token.
    fn match_segment(&self, segment: &Segment, start: usize, end: usize) -> Option<usize> {
        let mut pieces = segment.pieces.iter();
        pieces.try_fold(start, |at, piece| {
            let after = if at < end {
                self.match_piece(piece, at)
            } else {
                None
            };
            after.filter(|&after| after <= end)
        })
    }

    fn match_piece(&self, piece: &Piece, at: usize) -> Option<usize> {
        match piece {
            Piece::Exact(text) => (self.text(at) == &**text).then_some(at + 1),
            Piece::Text(texts) => self.match_strings(texts, at),
            Piece::Group(open, inner) => {
                let close = self.partners[at];
                let is_match = self.code(at).is(*open)
                    && close != UNPAIRED
                    && self.match_group(inner, at + 1, close as usize);
                is_match.then_some(close as usize + 1)
            }
        }
    }

    /// Matches a string, or all of those that are written next to each other.
    fn match_strings(&self, texts: &Texts, at: usize) -> Option<usize> {
        let before = at.checked_sub(1).map_or(Code::NONE, |at| self.code(at));
        if before == Code::PLACEHOLDER_CLOSE || (self.joins_strings && before.is_string()) {
            return None;
        }
        let mut after = self.end_of_string(at)?;
        let read = |from: usize, to: usize| {
            Quoted::read(&self.source[self.tokens[from].start()..self.tokens[to - 1].end()])
        };
        let first = read(at, after)?;
        if !self.joins_strings || !self.code(after).is_string() {
            return texts.match_string(&first).then_some(after);
        }
        let (mut prefix, mut content) = (first.prefix.to_vec(), first.content.to_vec());
        while let Some(end) = self.end_of_string(after) {
            let next = read(after, end)?;
            prefix.extend_from_slice(next.prefix);
            content.extend_from_slice(next.content);
            after = end;
        }
        let whole = Quoted {
            prefix: &prefix,
            is_template: false,
            content: &content,
        };
        texts.match_string(&whole).then_some(after)
    }

    /// The token after a string, which has several tokens if there are placeholders in it.
    fn end_of_string(&self, at: usize) -> Option<usize> {
        let code = self.code(at);
        if code != Code::F_STRING_PIECE {
            return code.is_string().then_some(at + 1);
        }
        let mut next = at + 1;
        while self.code(next) == Code::PLACEHOLDER_OPEN && self.partners[next] != UNPAIRED {
            while self.code(next) == Code::PLACEHOLDER_OPEN && self.partners[next] != UNPAIRED {
                next = self.partners[next] as usize + 1;
            }
            if self.code(next) != Code::F_STRING_PIECE {
                return None;
            }
            next += 1;
        }
        Some(next)
    }
}

fn closes(open: Code, close: Code) -> bool {
    let pairs = [b"()", b"[]", b"{}"];
    let is_pair = |pair: &[u8; 2]| open.is(pair[0]) && close.is(pair[1]);
    pairs.into_iter().any(is_pair)
        || (open == Code::PLACEHOLDER_OPEN && close == Code::PLACEHOLDER_CLOSE)
}

fn narrow(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(UNPAIRED)
}
