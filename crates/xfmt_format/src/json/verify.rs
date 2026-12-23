use super::reader::Reader;
use crate::Unformattable;

const CHANGED: &str =
    "the result would not have the same values and comments, which is a bug in xfmt";

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    text: &'a [u8],
    is_comment: bool,
    /// Whether a comma comes before this token. A comma before a closing bracket means nothing.
    follows_comma: bool,
}

struct Tokens<'a> {
    reader: Reader<'a>,
    has_comma: bool,
}

impl<'a> Tokens<'a> {
    fn next(&mut self) -> Result<Option<Token<'a>>, Unformattable> {
        loop {
            self.reader.skip_space();
            if self.reader.peek() != Some(b',') {
                break;
            }
            self.reader.at += 1;
            self.has_comma = true;
        }
        let start = self.reader.at;
        let Some(byte) = self.reader.peek() else {
            return Ok(None);
        };
        if byte == b'/' {
            return Ok(Some(Token {
                text: self.reader.comment()?,
                is_comment: true,
                follows_comma: false,
            }));
        }
        let text = match byte {
            b'{' | b'}' | b'[' | b']' | b':' => {
                self.reader.at += 1;
                &self.reader.source[start..=start]
            }
            b'"' | b'\'' => self.reader.key()?,
            _ => {
                let word = self.reader.word();
                self.reader.at += word.len().max(1);
                &self.reader.source[start..self.reader.at]
            }
        };
        Ok(Some(Token {
            text,
            is_comment: false,
            follows_comma: std::mem::take(&mut self.has_comma) && !matches!(byte, b'}' | b']'),
        }))
    }
}

impl Token<'_> {
    fn is_same(&self, other: &Self) -> bool {
        if self.is_comment != other.is_comment || self.follows_comma != other.follows_comma {
            return false;
        }
        self.text == other.text || (self.is_comment && has_same_lines(self.text, other.text))
    }
}

fn has_same_lines(before: &[u8], after: &[u8]) -> bool {
    let lines = |text| <[u8]>::split(text, |byte: &u8| *byte == b'\n').map(<[u8]>::trim_ascii);
    lines(before).eq(lines(after))
}

/// Checks that two files have the same values and comments in the same order.
pub(super) fn same_tokens(before: Reader, after: Reader) -> Result<(), Unformattable> {
    let new = |reader| Tokens {
        reader,
        has_comma: false,
    };
    let (mut before, mut after) = (new(before), new(after));
    loop {
        let is_same = match (before.next()?, after.next()?) {
            (None, None) => return Ok(()),
            (Some(expected), Some(found)) => expected.is_same(&found),
            _ => false,
        };
        if !is_same {
            return Err(Unformattable {
                offset: before.reader.at,
                reason: CHANGED,
            });
        }
    }
}
