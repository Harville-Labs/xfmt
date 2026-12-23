use std::collections::HashMap;

/// The lines of a paragraph.
pub(super) struct Text<'a>(Vec<&'a str>);

struct Link<'a> {
    text: &'a str,
    address: &'a str,
    is_used: bool,
}

/// The lines like `[Go]: https://go.dev` in a comment.
#[derive(Default)]
pub(super) struct Links<'a> {
    links: Vec<Link<'a>>,
    known: HashMap<&'a str, usize>,
}

impl<'a> Links<'a> {
    /// Returns the text of a paragraph, or notes its links and returns `None` if it has only
    /// those.
    pub(super) fn paragraph(&mut self, lines: Vec<&'a str>) -> Option<Text<'a>> {
        let links: Option<Vec<_>> = lines.iter().map(|line| read_link(line)).collect();
        let Some(links) = links else {
            return Some(Text(lines));
        };
        for (text, address) in links {
            self.known.entry(text).or_insert(self.links.len());
            self.links.push(Link {
                text,
                address,
                is_used: false,
            });
        }
        None
    }

    /// Writes the links that the comment uses, and then the others.
    pub(super) fn write(&self, out: &mut String) {
        for is_used in [true, false] {
            let mut links = self.links.iter().filter(|link| link.is_used == is_used);
            let mut next = links.next();
            if next.is_some() {
                out.push('\n');
            }
            while let Some(link) = next {
                for part in ["[", link.text, "]: ", link.address, "\n"] {
                    out.push_str(part);
                }
                next = links.next();
            }
        }
    }

    pub(super) fn write_text(&mut self, text: &Text<'a>, indent: &str, out: &mut String) {
        let text = text.0.join("\n");
        self.note_uses(&text);
        let text = replace_quotes(&text);
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                out.push('\n');
                out.push_str(indent);
            }
            out.push_str(line);
        }
    }

    fn note_uses(&mut self, text: &str) {
        if self.links.is_empty() {
            return;
        }
        let mut name = String::new();
        let mut is_open = false;
        for letter in text.chars() {
            match letter {
                '[' => is_open = true,
                ']' => {
                    if is_open && let Some(&index) = self.known.get(name.as_str()) {
                        self.links[index].is_used = true;
                    }
                    is_open = false;
                    name.clear();
                }
                '\n' | '\t' if is_open => name.push(' '),
                _ if is_open => name.push(letter),
                _ => {}
            }
        }
    }
}

fn read_link(line: &str) -> Option<(&str, &str)> {
    let (text, rest) = line.strip_prefix('[')?.split_once("]:")?;
    let address = rest.strip_prefix([' ', '\t'])?.trim();
    let (scheme, _) = address.split_once("://")?;
    is_scheme(scheme).then_some((text, address))
}

fn is_scheme(text: &str) -> bool {
    matches!(
        text,
        "file" | "ftp" | "gopher" | "http" | "https" | "mailto" | "nntp"
    )
}

/// Turns ` `` ` and `''` into the quotation marks they stand for, except inside addresses.
fn replace_quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut written = 0;
    while let Some(letter) = text[at..].chars().next() {
        let rest = &text[at..];
        if letter.is_ascii_alphabetic()
            && let Some(length) = address_length(rest)
        {
            at += length;
            continue;
        }
        if letter.is_alphabetic() || letter == '_' {
            let is_part =
                |letter: char| letter.is_alphabetic() || letter == '_' || letter.is_ascii_digit();
            at += rest.len() - rest.trim_start_matches(is_part).len();
            continue;
        }
        if rest.starts_with("```") {
            at += 3;
            continue;
        }
        let quote = if rest.starts_with("``") {
            '“'
        } else if rest.starts_with("''") {
            '”'
        } else {
            at += letter.len_utf8();
            continue;
        };
        out.push_str(&text[written..at]);
        out.push(quote);
        at += 2;
        written = at;
    }
    out.push_str(&text[written..]);
    out
}

/// Returns the length of the web address that `text` starts with.
fn address_length(text: &str) -> Option<usize> {
    let head = text.as_bytes().get(..text.len().min(9))?;
    let colon = memchr::memchr(b':', head)?;
    let bytes = text.as_bytes();
    if !bytes[colon..].starts_with(b"://") || !is_scheme(&text[..colon]) {
        return None;
    }
    let is_host = |byte: u8| {
        byte.is_ascii_alphanumeric()
            || matches!(byte, b'_' | b'@' | b'-' | b'.' | b'[' | b']' | b':')
    };
    let is_mark = |byte: u8| matches!(byte, b'.' | b',' | b':' | b';' | b'?' | b'!');
    let mut at = colon + 3;
    if !bytes
        .get(at)
        .is_some_and(|&byte| is_host(byte) && !is_mark(byte))
    {
        return None;
    }
    let mut end = at;
    while let Some(&byte) = bytes.get(at)
        && is_host(byte)
    {
        at += 1;
        if !is_mark(byte) {
            end = at;
        }
    }
    at = end;
    let mut open = Vec::new();
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        match byte {
            _ if is_mark(byte) => continue,
            b'(' => open.push(b')'),
            b'{' => open.push(b'}'),
            b'[' => open.push(b']'),
            b')' | b'}' | b']' => {
                if open.pop() != Some(byte) {
                    break;
                }
            }
            _ if byte.is_ascii_alphanumeric() || b"$'*+&#=@~_/-%".contains(&byte) => {}
            _ => break,
        }
        if open.is_empty() {
            end = at;
        }
    }
    Some(end)
}
