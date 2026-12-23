use memchr::{memchr, memchr2, memchr3};

/// Finds the comments of a YAML document, and none in quotes or in a block of text.
pub(super) fn comments(source: &[u8], visit: impl FnMut(usize, usize)) {
    let mut reader = Reader {
        source,
        visit,
        at: 0,
        parent: None,
        starts_value: true,
        depth: 0,
        has_unclosed_quote: false,
    };
    while reader.at < source.len() {
        reader.line();
    }
}

struct Reader<'a, V> {
    source: &'a [u8],
    visit: V,
    at: usize,
    /// The column that a block of text has to be deeper than.
    parent: Option<usize>,
    /// Whether a value can start here, so that a quote isn't part of a word.
    starts_value: bool,
    /// How many `[` and `{` are open.
    depth: usize,
    has_unclosed_quote: bool,
}

impl<V: FnMut(usize, usize)> Reader<'_, V> {
    fn line(&mut self) {
        let start = self.at;
        self.starts_value = true;
        self.parent = None;
        if self.source[start..].starts_with(b"---") && self.ends_word(start + 3) {
            self.depth = 0;
            self.at += 3;
        }
        while let Some(&byte) = self.source.get(self.at) {
            match byte {
                b'\n' => {
                    self.at += 1;
                    return;
                }
                b' ' | b'\t' | b'\r' => self.at += 1,
                b'#' if self.follows_space() => self.comment(),
                b':' if self.ends_word(self.at + 1) => {
                    self.at += 1;
                    self.starts_value = true;
                }
                b',' if self.depth > 0 => {
                    self.at += 1;
                    self.starts_value = true;
                }
                b']' | b'}' if self.depth > 0 => {
                    self.at += 1;
                    self.depth -= 1;
                    self.starts_value = false;
                }
                _ if self.starts_value => {
                    if self.value(start, byte) {
                        return;
                    }
                }
                _ => self.skip_word(),
            }
        }
    }

    /// Reads the start of a value. Returns whether that was a block of text, which ends the line.
    fn value(&mut self, line: usize, byte: u8) -> bool {
        match byte {
            b'-' | b'?' if self.ends_word(self.at + 1) => {
                self.parent = Some(self.at - line);
                self.at += 1;
            }
            b'[' | b'{' => {
                self.depth += 1;
                self.at += 1;
            }
            b'!' | b'&' => {
                let rest = &self.source[self.at..];
                self.at += rest
                    .iter()
                    .position(u8::is_ascii_whitespace)
                    .unwrap_or(rest.len());
            }
            b'"' | b'\'' => {
                self.set_parent(line);
                self.starts_value = false;
                self.at = self.quote_end(byte).unwrap_or(self.at + 1);
            }
            b'|' | b'>' if self.depth == 0 && self.is_block_header() => {
                let above = (self.at - line).checked_sub(1);
                let is_alone = self.source[line..self.at].trim_ascii().is_empty();
                self.parent = self.parent.or(above.filter(|_| is_alone));
                self.block();
                return true;
            }
            _ => {
                self.set_parent(line);
                self.starts_value = false;
                self.skip_word();
            }
        }
        false
    }

    /// Remembers the column of the first word of a line, which is its key.
    fn set_parent(&mut self, line: usize) {
        let column = self.at - line;
        let only_dashes = self.source[line..self.at]
            .iter()
            .all(|byte| matches!(byte, b' ' | b'-' | b'?'));
        if only_dashes {
            self.parent = Some(column);
        }
    }

    fn skip_word(&mut self) {
        let rest = &self.source[self.at + 1..];
        let next = if self.depth > 0 {
            rest.iter().position(|byte| b":#\n,]}".contains(byte))
        } else {
            memchr3(b':', b'#', b'\n', rest)
        };
        self.at = next.map_or(self.source.len(), |next| self.at + 1 + next);
        if self.source.get(self.at) == Some(&b'#') && !self.follows_space() {
            self.at += 1;
        }
    }

    fn comment(&mut self) {
        let end = self.line_end(self.at);
        let text = &self.source[self.at..end];
        let end = end - usize::from(text.ends_with(b"\r"));
        (self.visit)(self.at, end);
        self.at = end;
    }

    fn quote_end(&mut self, quote: u8) -> Option<usize> {
        if self.has_unclosed_quote {
            return None;
        }
        let mut at = self.at + 1;
        while let Some(rest) = self.source.get(at..) {
            let next = if quote == b'"' {
                memchr2(b'"', b'\\', rest)
            } else {
                memchr(b'\'', rest)
            };
            let Some(next) = next else {
                break;
            };
            at += next;
            let is_escape = self.source[at] == b'\\'
                || (quote == b'\'' && self.source.get(at + 1) == Some(&b'\''));
            if !is_escape {
                return Some(at + 1);
            }
            at += 2;
        }
        self.has_unclosed_quote = true;
        None
    }

    /// Whether only an indentation, `+`, `-` and a comment follow a `|` or `>`.
    fn is_block_header(&self) -> bool {
        let rest = &self.source[self.at + 1..self.line_end(self.at)];
        let marks = rest
            .iter()
            .take_while(|byte| matches!(byte, b'+' | b'-' | b'0'..=b'9'))
            .count();
        let after = &rest[marks..];
        let text = after.trim_ascii_start();
        text.is_empty() || (text.starts_with(b"#") && text.len() < after.len())
    }

    /// Skips the lines of a block of text. They are deeper than its key.
    fn block(&mut self) {
        let end = self.line_end(self.at);
        let header = &self.source[self.at..end];
        if let Some(comment) = memchr(b'#', header) {
            self.at += comment;
            self.comment();
        }
        self.at = (end + 1).min(self.source.len());
        while self.at < self.source.len() {
            let end = self.line_end(self.at);
            let line = &self.source[self.at..end];
            let indent = line.iter().take_while(|&&byte| byte == b' ').count();
            let is_blank = line.trim_ascii().is_empty();
            let is_marker = line.starts_with(b"---") || line.starts_with(b"...");
            let is_inside = self.parent.map_or(!is_marker, |parent| indent > parent);
            if !is_blank && !is_inside {
                return;
            }
            self.at = (end + 1).min(self.source.len());
        }
    }

    fn follows_space(&self) -> bool {
        self.at == 0 || self.source[self.at - 1].is_ascii_whitespace()
    }

    fn ends_word(&self, at: usize) -> bool {
        self.source.get(at).is_none_or(u8::is_ascii_whitespace)
    }

    fn line_end(&self, from: usize) -> usize {
        memchr(b'\n', &self.source[from..]).map_or(self.source.len(), |end| from + end)
    }
}
