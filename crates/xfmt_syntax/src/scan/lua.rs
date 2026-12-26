use memchr::{memchr, memmem};

use super::{Kind, Span};

/// Finds the comments and texts of a Lua or Luau file.
pub(super) fn scan(source: &[u8], visit: impl FnMut(Span)) {
    let mut reader = Reader {
        source,
        visit,
        at: 0,
        values: Vec::new(),
        unclosed: Vec::new(),
    };
    if source.starts_with(b"#") {
        reader.emit(Kind::LineComment, reader.line_end(0));
    }
    while let Some(&byte) = source.get(reader.at) {
        reader.step(byte);
    }
}

struct Reader<'a, V> {
    source: &'a [u8],
    visit: V,
    at: usize,
    /// How many `{` are open in each value of a backtick text.
    values: Vec<u32>,
    /// The levels of long brackets that never close in the rest of the file.
    unclosed: Vec<usize>,
}

impl<V: FnMut(Span)> Reader<'_, V> {
    fn emit(&mut self, kind: Kind, end: usize) {
        let start = self.at;
        self.at = end;
        (self.visit)(Span { kind, start, end });
    }

    fn line_end(&self, from: usize) -> usize {
        memchr(b'\n', &self.source[from..]).map_or(self.source.len(), |length| from + length)
    }

    fn step(&mut self, byte: u8) {
        match byte {
            b'-' if self.source[self.at..].starts_with(b"--") => match self.long_end(self.at + 2) {
                Some(end) => self.emit(Kind::BlockComment, end),
                None => self.emit(Kind::LineComment, self.line_end(self.at)),
            },
            b'[' => match self.long_end(self.at) {
                Some(end) => self.emit(Kind::String, end),
                None => self.at += 1,
            },
            b'"' | b'\'' => self.text(byte),
            b'`' => self.template(),
            b'{' => {
                if let Some(open) = self.values.last_mut() {
                    *open += 1;
                }
                self.at += 1;
            }
            b'}' => match self.values.last_mut() {
                Some(0) => {
                    self.values.pop();
                    self.template();
                }
                Some(open) => {
                    *open -= 1;
                    self.at += 1;
                }
                None => self.at += 1,
            },
            _ => self.at += 1,
        }
    }

    /// Reads a text between quotes. One that never ends hides the rest of its line.
    fn text(&mut self, quote: u8) {
        let mut end = self.at + 1;
        while let Some(&byte) = self.source.get(end) {
            match byte {
                b'\\' => end = after_escape(self.source, end),
                b'\n' => break,
                _ if byte == quote => return self.emit(Kind::String, end + 1),
                _ => end += 1,
            }
        }
        self.at = end;
    }

    /// Reads the text of a backtick string up to its end or the next value.
    fn template(&mut self) {
        let mut end = self.at + 1;
        while let Some(&byte) = self.source.get(end) {
            match byte {
                b'\\' => end = after_escape(self.source, end),
                b'`' => return self.emit(Kind::String, end + 1),
                b'{' => {
                    self.values.push(0);
                    return self.emit(Kind::String, end + 1);
                }
                b'\n' => break,
                _ => end += 1,
            }
        }
        self.at = end;
    }

    /// The end of a text or comment that `[[` or `[=[` starts.
    fn long_end(&mut self, start: usize) -> Option<usize> {
        let rest = self.source.get(start..)?.strip_prefix(b"[")?;
        let level = rest.iter().take_while(|&&byte| byte == b'=').count();
        if rest.get(level) != Some(&b'[') || self.unclosed.contains(&level) {
            return None;
        }
        let mut close = vec![b'='; level + 2];
        close[0] = b']';
        close[level + 1] = b']';
        let body = start + level + 2;
        let end = memmem::find(&self.source[body..], &close);
        if end.is_none() {
            self.unclosed.push(level);
        }
        end.map(|length| body + length + close.len())
    }
}

/// The end of an escape, which for `\z` includes the white space after it.
fn after_escape(source: &[u8], at: usize) -> usize {
    let end = (at + 2).min(source.len());
    if source.get(at + 1) != Some(&b'z') {
        return end;
    }
    let blank = source[end..]
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace());
    end + blank.count()
}
