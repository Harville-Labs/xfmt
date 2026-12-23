use super::class::{CLASSES, ENDS_BASIC, ENDS_LITERAL, KEY, WORD};
use crate::Widths;

const MAX_DEPTH: usize = 8;

/// A statement that is already formatted, so its bytes can be copied.
#[derive(Debug, Clone, Copy)]
pub(super) struct Settled {
    /// Where the line break after the statement is.
    pub(super) end: usize,
    pub(super) key_width: usize,
}

struct Matcher<'a> {
    source: &'a [u8],
    widths: Widths,
    at: usize,
}

/// Reads `key = value`, with nothing after it, if it is already formatted.
pub(super) fn entry(source: &[u8], start: usize, widths: Widths) -> Option<Settled> {
    let mut matcher = Matcher {
        source,
        widths,
        at: start,
    };
    matcher.key()?;
    let key_width = matcher.at - start;
    matcher.text(b" = ")?;
    let opener = matcher.peek()?;
    if opener == b'[' && source.get(matcher.at + 1) == Some(&b'\n') {
        matcher.at += 2;
        matcher.items()?;
    } else {
        matcher.value(0)?;
        if matches!(opener, b'[' | b'{') && matcher.at - start > widths.line {
            return None;
        }
    }
    matcher.end(key_width)
}

/// Reads `[table]` or `[[table]]`, with nothing after it, if it is already formatted.
pub(super) fn header(source: &[u8], start: usize, widths: Widths) -> Option<Settled> {
    let mut matcher = Matcher {
        source,
        widths,
        at: start + 1,
    };
    let is_array = matcher.text(b"[").is_some();
    matcher.key()?;
    if is_array {
        matcher.text(b"]")?;
    }
    matcher.text(b"]")?;
    matcher.end(0)
}

/// Reads a comment, if no spaces end it.
pub(super) fn comment(source: &[u8], start: usize) -> Option<Settled> {
    let end = start + memchr::memchr(b'\n', &source[start..])?;
    (!source[end - 1].is_ascii_whitespace()).then_some(Settled { end, key_width: 0 })
}

impl Matcher<'_> {
    fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    #[inline]
    fn text<const N: usize>(&mut self, text: &[u8; N]) -> Option<()> {
        let is_next = self.source.get(self.at..)?.first_chunk() == Some(text);
        self.at += if is_next { N } else { 0 };
        is_next.then_some(())
    }

    fn end(&self, key_width: usize) -> Option<Settled> {
        (self.peek() == Some(b'\n')).then_some(Settled {
            end: self.at,
            key_width,
        })
    }

    fn until(&mut self, is_end: impl Fn(u8) -> bool) -> Option<usize> {
        let rest = &self.source[self.at..];
        let length = rest
            .iter()
            .position(|&byte| is_end(CLASSES[usize::from(byte)]))?;
        self.at += length;
        Some(length)
    }

    fn key(&mut self) -> Option<()> {
        loop {
            if self.peek()? == b'"' {
                self.string(ENDS_BASIC)?;
            } else if self.until(|class| class & KEY == 0)? == 0 {
                return None;
            }
            if self.peek()? != b'.' {
                return Some(());
            }
            self.at += 1;
        }
    }

    fn string(&mut self, end_class: u8) -> Option<()> {
        let quote = self.source[self.at];
        self.at += 1;
        let start = self.at;
        loop {
            self.until(|class| class & end_class != 0)?;
            match self.source[self.at] {
                b'\\' if self.source.get(self.at + 1)? != &b'\n' => self.at += 2,
                byte if byte == quote => break,
                _ => return None,
            }
        }
        self.at += 1;
        let is_long = self.at == start + 1 && self.peek() == Some(quote);
        (!is_long && self.source[start..self.at].is_ascii()).then_some(())
    }

    fn value(&mut self, depth: usize) -> Option<()> {
        match self.peek()? {
            b'"' => self.string(ENDS_BASIC),
            b'\'' => self.string(ENDS_LITERAL),
            b'[' if depth < MAX_DEPTH => self.list(depth),
            b'{' if depth < MAX_DEPTH => self.table(depth),
            _ => (self.until(|class| class & WORD == 0)? > 0).then_some(()),
        }
    }

    fn list(&mut self, depth: usize) -> Option<()> {
        self.at += 1;
        if self.text(b"]").is_some() {
            return Some(());
        }
        loop {
            self.value(depth + 1)?;
            if self.text(b"]").is_some() {
                return Some(());
            }
            self.text(b", ")?;
        }
    }

    fn table(&mut self, depth: usize) -> Option<()> {
        self.at += 1;
        if self.text(b"}").is_some() {
            return Some(());
        }
        self.text(b" ")?;
        loop {
            self.key()?;
            self.text(b" = ")?;
            self.value(depth + 1)?;
            if self.text(b" }").is_some() {
                return Some(());
            }
            self.text(b", ")?;
        }
    }

    fn margin(&mut self) -> Option<()> {
        for _ in 0..self.widths.indent {
            self.text(b" ")?;
        }
        Some(())
    }

    fn items(&mut self) -> Option<()> {
        let Widths { indent, line } = self.widths;
        self.margin()?;
        loop {
            let start = self.at;
            let opener = self.peek()?;
            self.value(1)?;
            if matches!(opener, b'[' | b'{') && self.at - start + indent > line {
                return None;
            }
            while !matches!(opener, b'"' | b'\'' | b'[' | b'{') && self.text(b", ").is_some() {
                if self.until(|class| class & WORD == 0)? == 0 {
                    return None;
                }
                if self.at - start + indent >= line {
                    return None;
                }
            }
            self.text(b",\n")?;
            if self.text(b"]").is_some() {
                return Some(());
            }
            self.margin()?;
        }
    }
}
