/// What a run of lines is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Span {
    Code,
    Heading,
    List,
    /// A line that stands alone and looks like a title, as headings did before Go 1.19.
    OldHeading,
    Paragraph,
}

/// The parts of a comment, with their first line and the one behind their last.
pub(super) struct Spans<'a> {
    lines: &'a [&'a str],
    at: usize,
    /// Lines before this one count as indented.
    forced: usize,
}

impl<'a> Spans<'a> {
    pub(super) fn new(lines: &'a [&'a str]) -> Self {
        Self {
            lines,
            at: 0,
            forced: 0,
        }
    }

    fn is_blank(&self, at: usize) -> bool {
        self.lines.get(at).is_some_and(|line| line.is_empty())
    }

    fn is_list(&self, at: usize) -> bool {
        self.lines
            .get(at)
            .is_some_and(|line| marker(line).is_some())
    }

    fn indented(&mut self, start: usize) -> (Span, usize, usize) {
        let lines = self.lines;
        let mut joins_items = self.is_list(start) && start < self.forced;
        let mut end = start + 1;
        while end < lines.len()
            && (self.is_blank(end)
                || end < self.forced
                || is_indented(lines[end])
                || joins_items && self.is_list(end))
        {
            joins_items &= !self.is_blank(end);
            end += 1;
        }
        self.at = end;
        while end > start && self.is_blank(end - 1) {
            end -= 1;
        }
        if lines.get(end).is_some_and(|line| line.starts_with('}')) {
            end += 1;
        }
        self.at = end;
        let kind = if self.is_list(start) {
            Span::List
        } else {
            Span::Code
        };
        (kind, start, end)
    }

    fn plain(&mut self, start: usize) -> Option<(Span, usize, usize)> {
        let lines = self.lines;
        let mut end = start + 1;
        while end < lines.len() && !self.is_blank(end) && !is_indented(lines[end]) {
            end += 1;
        }
        let behind = end;
        if behind < lines.len() && !self.is_blank(behind) && !self.is_list(behind) {
            if self.is_list(behind - 1) {
                self.forced = behind;
                end -= 1;
                while end > start && self.is_list(end - 1) {
                    end -= 1;
                }
            } else if lines[behind - 1].ends_with(['{', '\\']) {
                self.forced = behind;
                end -= 1;
            }
            if start == end && self.forced > start {
                return None;
            }
        }
        self.at = end;
        let kind = match end - start {
            1 if is_heading(lines[start]) => Span::Heading,
            1 if is_old_heading(lines, start) => Span::OldHeading,
            _ => Span::Paragraph,
        };
        Some((kind, start, end))
    }
}

impl Iterator for Spans<'_> {
    type Item = (Span, usize, usize);

    fn next(&mut self) -> Option<Self::Item> {
        while self.is_blank(self.at) {
            self.at += 1;
        }
        let start = self.at;
        let line = self.lines.get(start)?;
        if start >= self.forced
            && !is_indented(line)
            && let Some(span) = self.plain(start)
        {
            return Some(span);
        }
        Some(self.indented(start))
    }
}

fn is_indented(line: &str) -> bool {
    line.starts_with([' ', '\t'])
}

fn leading_space(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// Removes the blank lines around `lines`, and the indentation that all of them share.
pub(super) fn unindent(lines: &mut Vec<&str>) {
    let trim = |lines: &mut Vec<&str>| {
        while lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }
        let start = lines.iter().take_while(|line| line.is_empty()).count();
        lines.drain(..start);
    };
    trim(lines);
    let mut prefix = lines.first().map_or("", |line| leading_space(line));
    for line in lines.iter().filter(|line| !line.is_empty()) {
        let shared = prefix.bytes().zip(line.bytes());
        let length = shared.take_while(|(left, right)| left == right).count();
        prefix = &prefix[..length];
    }
    let length = prefix.len();
    for line in lines.iter_mut() {
        *line = line.get(length..).unwrap_or(line);
        if line.trim().is_empty() {
            *line = "";
        }
    }
    trim(lines);
}

/// Splits a line that starts an item of a list into its number, which is empty for a bullet, and
/// the text behind that.
pub(super) fn marker(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    let (number, rest) = if let Some(rest) = line.strip_prefix(['•', '*', '+', '-']) {
        ("", rest)
    } else {
        let rest = line.trim_start_matches(|letter: char| letter.is_ascii_digit());
        let number = &line[..line.len() - rest.len()];
        if number.is_empty() {
            return None;
        }
        (number, rest.strip_prefix(['.', ')'])?)
    };
    (is_indented(rest) && !rest.trim().is_empty()).then_some((number, rest))
}

fn is_heading(line: &str) -> bool {
    line.strip_prefix('#')
        .is_some_and(|rest| is_indented(rest) && !rest.trim().is_empty())
}

fn is_old_heading(lines: &[&str], at: usize) -> bool {
    let is_alone = at > 0
        && lines[at - 1].is_empty()
        && at + 2 < lines.len()
        && lines[at + 1].is_empty()
        && !is_indented(lines[at + 2]);
    if !is_alone {
        return false;
    }
    let line = lines[at].trim();
    let ends_well = |letter: char| letter.is_alphabetic() || letter.is_numeric();
    line.starts_with(char::is_uppercase)
        && line.ends_with(ends_well)
        && !line.contains([
            ';', ':', '!', '?', '+', '*', '/', '=', '[', ']', '{', '}', '_', '^', '°', '&', '§',
            '~', '%', '#', '@', '<', '"', '>', '\\',
        ])
        && line
            .split('\'')
            .skip(1)
            .all(|rest| rest == "s" || rest.starts_with("s "))
        && line
            .split('.')
            .skip(1)
            .all(|rest| !rest.is_empty() && !rest.starts_with(' '))
}
