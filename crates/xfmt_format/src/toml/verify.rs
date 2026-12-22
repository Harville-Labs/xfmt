use super::reader::Reader;
use crate::Unformattable;

const CHANGED: &str =
    "the result would not have the same values and comments, which is a bug in xfmt";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Token<'a> {
    text: &'a [u8],
    /// Whether a comma comes before this token. A comma before `]` means nothing.
    follows_comma: bool,
    /// Whether a line break comes before this token, where that ends a statement.
    starts_line: bool,
}

struct Tokens<'a> {
    reader: Reader<'a>,
    depth: usize,
    has_comma: bool,
    has_line_break: bool,
}

impl<'a> Tokens<'a> {
    fn new(source: &'a [u8]) -> Self {
        Self {
            reader: Reader { source, at: 0 },
            depth: 0,
            has_comma: false,
            has_line_break: true,
        }
    }

    fn next(&mut self) -> Result<Option<Token<'a>>, Unformattable> {
        loop {
            self.has_line_break |= self.reader.skip_gap().newlines > 0;
            if !self.reader.eat(b',') {
                break;
            }
            if self.has_comma {
                return self.reader.fail("two commas have nothing between them");
            }
            self.has_comma = true;
        }
        let start = self.reader.at;
        let Some(byte) = self.reader.peek() else {
            return Ok(None);
        };
        let starts_line = self.has_line_break && self.depth == 0;
        if byte == b'#' {
            let text = self.reader.comment();
            return Ok(Some(Token {
                text,
                follows_comma: false,
                starts_line,
            }));
        }
        let text = match byte {
            b'"' | b'\'' => self.reader.scalar()?,
            b'[' | b'{' | b']' | b'}' | b'=' | b'.' => {
                self.reader.at += 1;
                match byte {
                    b'[' | b'{' => self.depth += 1,
                    b']' | b'}' => self.depth = self.depth.saturating_sub(1),
                    _ => {}
                }
                &self.reader.source[start..=start]
            }
            _ => {
                let is_word = |byte: &u8| !b" \t\n#,\"'[]{}=.".contains(byte);
                let rest = &self.reader.source[start..];
                let length = rest.iter().take_while(|byte| is_word(byte)).count();
                self.reader.at += length;
                &rest[..length]
            }
        };
        let follows_comma = std::mem::take(&mut self.has_comma) && byte != b']';
        self.has_line_break = false;
        Ok(Some(Token {
            text,
            follows_comma,
            starts_line,
        }))
    }
}

/// Checks that two files have the same values and comments in the same order.
pub(super) fn same_tokens(source: &[u8], out: &[u8]) -> Result<(), Unformattable> {
    if source == out {
        return Ok(());
    }
    let (mut before, mut after) = (Tokens::new(source), Tokens::new(out));
    loop {
        let expected = before.next()?;
        if expected != after.next()? {
            return before.reader.fail(CHANGED);
        }
        if expected.is_none() {
            return Ok(());
        }
    }
}
