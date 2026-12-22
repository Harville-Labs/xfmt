use std::collections::HashSet;

use super::{
    event::{Event, Kind},
    reader::{is_blank, line_end, quoted, skip_spaces},
};
use crate::{Unformattable, mistakes::Mistake};

/// Words that YAML 1.1 reads as booleans and YAML 1.2 reads as text.
const AMBIGUOUS: [&[u8]; 12] = [
    b"yes", b"Yes", b"YES", b"no", b"No", b"NO", b"on", b"On", b"ON", b"off", b"Off", b"OFF",
];

/// A key without its quotes, and whether it can only be text.
type Name<'a> = (bool, &'a [u8]);

pub(super) struct Finder<'a, R> {
    source: &'a [u8],
    report: &'a mut R,
    keys: HashSet<(u32, Name<'a>)>,
    anchors: HashSet<&'a [u8]>,
    /// The mapping at each depth. A sequence has a number too, but no keys.
    open: Vec<u32>,
    last_mapping: u32,
    is_tagged: bool,
}

/// An open bracket.
struct Bracket {
    /// The number of the mapping, if it is a `{`.
    mapping: Option<u32>,
    is_in_value: bool,
}

impl<'a, R: FnMut(Mistake, usize)> Finder<'a, R> {
    pub(super) fn new(source: &'a [u8], report: &'a mut R) -> Self {
        Self {
            source,
            report,
            keys: HashSet::new(),
            anchors: HashSet::new(),
            open: Vec::new(),
            last_mapping: 0,
            is_tagged: false,
        }
    }

    pub(super) fn find(mut self, events: &[Event]) -> Result<(), Unformattable> {
        for event in events {
            let (start, end) = (event.start as usize, event.end as usize);
            match event.kind {
                Kind::Start | Kind::Finish => {
                    self.open.clear();
                    self.anchors.clear();
                }
                Kind::Key | Kind::Dash => {
                    let depth = event.depth as usize;
                    self.open.truncate(depth + usize::from(!event.opens));
                    if event.opens {
                        let mapping = self.next_mapping();
                        self.open.push(mapping);
                    }
                    if event.kind == Kind::Key {
                        self.key(start, end, self.open.last().copied());
                    }
                    self.is_tagged = false;
                }
                Kind::Property => self.property(start, end),
                Kind::Scalar => self.scalar(start, end),
                Kind::Flow => self.flow(start, end)?,
                Kind::Block => self.is_tagged = false,
                Kind::Directive | Kind::Comment | Kind::Trailing => {}
            }
        }
        Ok(())
    }

    fn next_mapping(&mut self) -> u32 {
        self.last_mapping += 1;
        self.last_mapping
    }

    fn property(&mut self, start: usize, end: usize) {
        match self.source[start] {
            b'&' => {
                self.anchors.insert(&self.source[start + 1..end]);
            }
            _ => self.is_tagged = true,
        }
    }

    fn key(&mut self, start: usize, end: usize, mapping: Option<u32>) {
        let mut at = start;
        while matches!(self.source[at], b'&' | b'!') {
            let word = self.word_end(at, end);
            self.property(at, word);
            at = skip_spaces(self.source, word);
        }
        self.alias(at, end);
        let text = &self.source[at..end];
        if let Some(mapping) = mapping
            && text != b"<<"
            && !self.keys.insert((mapping, name(text)))
        {
            (self.report)(Mistake::DuplicateKey, at);
        }
    }

    fn word_end(&self, start: usize, end: usize) -> usize {
        let is_end = |&byte: &u8| b" \t\n".contains(&byte);
        let rest = &self.source[start..end];
        start + rest.iter().position(is_end).unwrap_or(rest.len())
    }

    fn alias(&mut self, start: usize, end: usize) {
        let text = &self.source[start..end];
        if text.first() == Some(&b'*') && !self.anchors.contains(&text[1..]) {
            (self.report)(Mistake::UndefinedAlias, start);
        }
    }

    fn scalar(&mut self, start: usize, end: usize) {
        self.alias(start, end);
        let is_tagged = std::mem::take(&mut self.is_tagged);
        if !is_tagged && AMBIGUOUS.contains(&&self.source[start..end]) {
            (self.report)(Mistake::AmbiguousBoolean, start);
        }
    }

    fn flow(&mut self, start: usize, end: usize) -> Result<(), Unformattable> {
        let mut brackets: Vec<Bracket> = Vec::new();
        let mut at = start;
        while at < end {
            let byte = self.source[at];
            match byte {
                b' ' | b'\t' | b'\n' => at += 1,
                b'#' => at = line_end(self.source, at),
                b'[' | b'{' => {
                    let mapping = (byte == b'{').then(|| self.next_mapping());
                    brackets.push(Bracket {
                        mapping,
                        is_in_value: false,
                    });
                    self.is_tagged = false;
                    at += 1;
                }
                b']' | b'}' => {
                    brackets.pop();
                    at += 1;
                }
                b',' | b':' => {
                    if let Some(bracket) = brackets.last_mut() {
                        bracket.is_in_value = byte == b':';
                    }
                    self.is_tagged = false;
                    at += 1;
                }
                b'&' | b'!' => {
                    let is_end = |&byte: &u8| b" \t\n,[]{}".contains(&byte);
                    let rest = &self.source[at..end];
                    let word = at + rest.iter().position(is_end).unwrap_or(rest.len());
                    self.property(at, word);
                    at = word;
                }
                _ => {
                    let is_quoted = matches!(byte, b'"' | b'\'');
                    let token = if is_quoted {
                        quoted(self.source, at)?
                    } else {
                        self.plain_end(at, end)
                    };
                    let mut next = token;
                    while next < end && is_blank(self.source.get(next)) {
                        next += 1;
                    }
                    let bracket = brackets.last();
                    let is_key = self.source[next] == b':'
                        && bracket.is_some_and(|bracket| !bracket.is_in_value);
                    if is_key {
                        let mapping = bracket.and_then(|bracket| bracket.mapping);
                        self.key(at, token, mapping);
                    } else {
                        self.scalar(at, token);
                    }
                    at = token;
                }
            }
        }
        Ok(())
    }

    /// Finds the end of a plain scalar in brackets. It is never empty.
    fn plain_end(&self, start: usize, end: usize) -> usize {
        let mut at = start + 1;
        while at < end {
            let next = self.source.get(at + 1);
            let is_end = match self.source[at] {
                b',' | b'[' | b']' | b'{' | b'}' => true,
                b':' => is_blank(next) || matches!(next, Some(b',' | b'[' | b']' | b'{' | b'}')),
                b'#' => is_blank(self.source.get(at - 1)),
                _ => false,
            };
            if is_end {
                break;
            }
            at += 1;
        }
        start + self.source[start..at].trim_ascii_end().len()
    }
}

/// Reads a key so that `a` and `"a"` are the same, but `1` and `"1"` are not.
fn name(text: &[u8]) -> Name<'_> {
    if let [quote @ (b'"' | b'\''), inner @ .., _] = text {
        let has_escape = inner.contains(&if *quote == b'"' { b'\\' } else { b'\'' });
        return (true, if has_escape { text } else { inner });
    }
    let is_number = text
        .first()
        .is_some_and(|byte| byte.is_ascii_digit() || b"+-.~".contains(byte));
    let words: [&[u8]; 3] = [b"true", b"false", b"null"];
    let is_word = words.iter().any(|word| text.eq_ignore_ascii_case(word));
    (!is_number && !is_word && !AMBIGUOUS.contains(&text), text)
}
