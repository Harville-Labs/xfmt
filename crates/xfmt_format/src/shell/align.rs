use memchr::memrchr;

struct Mark {
    /// Where the space before the comment is.
    at: usize,
    width: usize,
    line: usize,
}

/// Lines up the comments at the ends of neighbouring lines.
#[derive(Default)]
pub(super) struct Comments {
    marks: Vec<Mark>,
}

impl Comments {
    /// Adds the space before a comment that ends the line.
    pub(super) fn add(&mut self, out: &mut Vec<u8>, line_start: usize, line: usize) {
        self.marks.push(Mark {
            at: out.len(),
            width: width(&out[line_start..]),
            line,
        });
        out.push(b' ');
    }

    /// Lines up the comments so far unless the line being ended has one too.
    pub(super) fn end_line(&mut self, out: &mut Vec<u8>, line: usize) {
        if self.marks.last().is_some_and(|last| last.line < line) {
            self.finish(out);
        }
    }

    pub(super) fn finish(&mut self, out: &mut Vec<u8>) {
        let widest = self.marks.iter().map(|mark| mark.width).max().unwrap_or(0);
        if let [first, _, ..] = self.marks.as_slice() {
            let tail = out.split_off(first.at);
            let start = first.at;
            for (index, mark) in self.marks.iter().enumerate() {
                let end = self
                    .marks
                    .get(index + 1)
                    .map_or(start + tail.len(), |next| next.at);
                out.resize(out.len() + widest - mark.width, b' ');
                out.extend_from_slice(&tail[mark.at - start..end - start]);
            }
        }
        self.marks.clear();
    }
}

/// Returns how many columns the last line of a text takes.
pub(super) fn width(text: &[u8]) -> usize {
    let line = memrchr(b'\n', text).map_or(0, |newline| newline + 1);
    let is_character = |byte: &&u8| **byte & 0xC0 != 0x80;
    text[line..].iter().filter(is_character).count()
}
