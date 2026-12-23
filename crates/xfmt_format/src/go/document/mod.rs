//! Rewrites the comment above a declaration the way gofmt does, so that lists, headings and code
//! all look alike.

mod block;
mod span;
mod text;

use memchr::memchr2_iter;

pub(super) use block::block_lines;
use span::{Span, Spans};
use text::{Links, Text};

/// The new comments, whose buffers can be used again.
#[derive(Default)]
pub(super) struct Document {
    output: String,
    /// Where each comment ends in `output`.
    ends: Vec<usize>,
}

impl Document {
    pub(super) fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub(super) fn comments(&self) -> impl Iterator<Item = &str> {
        let mut start = 0;
        self.ends.iter().map(move |&end| {
            let text = &self.output[start..end];
            start = end;
            text
        })
    }

    /// Rewrites a group of comments. Returns whether that is needed at all.
    pub(super) fn rewrite<'a>(&mut self, comments: impl Iterator<Item = &'a str> + Clone) -> bool {
        self.output.clear();
        self.ends.clear();
        if is_plain(comments.clone()) {
            return false;
        }
        let count = comments.clone().count();
        let Some(first) = comments.clone().next() else {
            return false;
        };
        if first.starts_with("/*") {
            if count > 1 || !first.contains('\n') || all_stars(first) {
                return false;
            }
            self.output.push_str("/*\n");
            write(&first[2..first.len() - 2], &mut self.output);
            self.output.push_str("*/");
            self.ends.push(self.output.len());
            return true;
        }
        let mut source = String::new();
        let mut directives = Vec::new();
        for comment in comments {
            let Some(text) = comment.strip_prefix("//") else {
                return false;
            };
            if is_directive(text) {
                directives.push(comment);
            } else {
                source.push_str(text.strip_prefix(' ').unwrap_or(text));
                source.push('\n');
            }
        }
        if source.is_empty() {
            return false;
        }
        let mut text = String::new();
        write(&source, &mut text);
        for line in text.lines() {
            let start = match line.as_bytes().first() {
                None | Some(b'\t') => "//",
                _ => "// ",
            };
            self.output.push_str(start);
            self.output.push_str(line);
            self.ends.push(self.output.len());
        }
        if !directives.is_empty() {
            self.output.push_str("//");
            self.ends.push(self.output.len());
        }
        for directive in directives {
            self.output.push_str(directive);
            self.ends.push(self.output.len());
        }
        true
    }
}

/// Whether nothing in these comments can change, because every line is plain text.
fn is_plain<'a>(comments: impl Iterator<Item = &'a str>) -> bool {
    let mut length = 0;
    let mut has_blank = false;
    for comment in comments {
        let Some(text) = comment.strip_prefix("//") else {
            return false;
        };
        let text = text.as_bytes();
        if text.is_empty() {
            if length == 0 || has_blank && length == 1 {
                return false;
            }
            has_blank = true;
            length = 0;
            continue;
        }
        if text[0] != b' ' || !text.get(1).is_some_and(u8::is_ascii_alphabetic) {
            return false;
        }
        if memchr2_iter(b'`', b'\'', text).any(|at| text.get(at + 1) == Some(&text[at])) {
            return false;
        }
        length += 1;
    }
    length > 0
}

/// Whether the text behind `//` is meant for a tool, such as `go:embed` or `line`.
pub(super) fn is_directive(text: &str) -> bool {
    if ["line ", "extern ", "export "]
        .iter()
        .any(|word| text.starts_with(word))
    {
        return true;
    }
    let Some((name, rest)) = text.split_once(':') else {
        return false;
    };
    let is_letter = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    !name.is_empty() && name.bytes().all(is_letter) && rest.bytes().next().is_some_and(is_letter)
}

/// Whether each line of a `/* */` comment starts with a star.
fn all_stars(text: &str) -> bool {
    text.split('\n').skip(1).all(|line| {
        let rest = line.trim_start_matches([' ', '\t']);
        rest.is_empty() && !line.is_empty() || rest.starts_with('*')
    })
}

enum Block<'a> {
    Paragraph(Text<'a>),
    Heading(&'a str),
    Code(Vec<&'a str>),
    List(List<'a>),
}

struct List<'a> {
    items: Vec<Item<'a>>,
    has_blank_before: bool,
    has_blank_between: bool,
}

struct Item<'a> {
    number: &'a str,
    paragraphs: Vec<Text<'a>>,
}

fn write(source: &str, out: &mut String) {
    let mut lines: Vec<&str> = source.split('\n').collect();
    span::unindent(&mut lines);
    let mut links = Links::default();
    let mut blocks = Vec::new();
    let mut previous = 0;
    for (kind, start, end) in Spans::new(&lines) {
        let lines = &lines[start..end];
        let block = match kind {
            Span::List => Some(Block::List(read_list(lines, previous < start, &mut links))),
            Span::Code => {
                let mut code = lines.to_vec();
                span::unindent(&mut code);
                Some(Block::Code(code))
            }
            Span::OldHeading => Some(Block::Heading(lines[0].trim())),
            Span::Heading => Some(Block::Heading(lines[0][1..].trim())),
            Span::Paragraph => links.paragraph(lines.to_vec()).map(Block::Paragraph),
        };
        blocks.extend(block);
        previous = end;
    }
    for (index, block) in blocks.iter().enumerate() {
        let needs_blank = match block {
            Block::List(list) => list.has_blank_before || list.is_loose(),
            _ => true,
        };
        if index > 0 && needs_blank {
            out.push('\n');
        }
        write_block(block, &mut links, out);
    }
    links.write(out);
}

impl List<'_> {
    fn is_loose(&self) -> bool {
        self.has_blank_between || self.items.iter().any(|item| item.paragraphs.len() != 1)
    }
}

fn read_list<'a>(lines: &[&'a str], has_blank_before: bool, links: &mut Links<'a>) -> List<'a> {
    let is_numbered = |number: &str| !number.is_empty();
    let first = span::marker(lines[0]);
    let numbered = first.is_some_and(|(number, _)| is_numbered(number));
    let mut list = List {
        items: Vec::new(),
        has_blank_before,
        has_blank_between: false,
    };
    let mut text = Vec::new();
    let mut flush = |list: &mut List<'a>, text: &mut Vec<&'a str>| {
        if let Some(item) = list.items.last_mut() {
            item.paragraphs
                .extend(links.paragraph(std::mem::take(text)));
        }
        text.clear();
    };
    for &line in lines {
        let mut line = line;
        if let Some((number, rest)) = span::marker(line)
            && is_numbered(number) == numbered
        {
            flush(&mut list, &mut text);
            list.items.push(Item {
                number,
                paragraphs: Vec::new(),
            });
            line = rest;
        }
        let line = line.trim();
        if line.is_empty() {
            list.has_blank_between = true;
            flush(&mut list, &mut text);
        } else {
            text.push(line);
        }
    }
    flush(&mut list, &mut text);
    list
}

fn write_block<'a>(block: &Block<'a>, links: &mut Links<'a>, out: &mut String) {
    match block {
        Block::Paragraph(text) => {
            links.write_text(text, "", out);
            out.push('\n');
        }
        Block::Heading(text) => {
            out.push_str("# ");
            out.push_str(text);
            out.push('\n');
        }
        Block::Code(lines) => {
            for line in lines {
                if !line.is_empty() {
                    out.push('\t');
                    out.push_str(line);
                }
                out.push('\n');
            }
        }
        Block::List(list) => {
            for (index, item) in list.items.iter().enumerate() {
                if index > 0 && list.is_loose() {
                    out.push('\n');
                }
                if item.number.is_empty() {
                    out.push_str("  - ");
                } else {
                    out.push(' ');
                    out.push_str(item.number);
                    out.push_str(". ");
                }
                for (index, text) in item.paragraphs.iter().enumerate() {
                    if index > 0 {
                        out.push_str("\n    ");
                    }
                    links.write_text(text, "    ", out);
                    out.push('\n');
                }
            }
        }
    }
}
