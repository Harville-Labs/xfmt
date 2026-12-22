//! Checks runs of imports and modules that were sorted.

use super::{
    lex,
    token::{Comment, Kind, Token},
    verify::Verifier,
};

/// Checks a sorted run against the text at `at`. Returns how long it is there, and the index of
/// the first comment after it.
pub(super) fn check(v: &Verifier, run: (u32, u32, u32), at: usize) -> Option<(usize, usize)> {
    let (first, end, count) = run;
    let length = length_of(&v.text[at..], count)?;
    let text = &v.text[at..at + length];
    let (mut tokens, mut comments) = (Vec::new(), Vec::new());
    lex::lex(text, &mut tokens, &mut comments).ok()?;
    let old = &v.tokens[first as usize..end as usize];
    let new = tokens.split(|token| token.kind == Kind::End).next()?;
    if names(old, v.source)? != names(new, text)? {
        return None;
    }
    let from = old.first()?.comments as usize;
    let to = v.tokens[end as usize - 1].comments as usize + trailing(v, end);
    (texts(&v.comments[from..to], v.source) == texts(&comments, text)).then_some((length, to))
}

/// Counts the comments at the end of the line of the last item.
fn trailing(v: &Verifier, end: u32) -> usize {
    let from = v.tokens[end as usize - 1].comments as usize;
    let to = v.tokens[end as usize].comments as usize;
    v.comments[from..to]
        .iter()
        .take_while(|comment| comment.lines == 0)
        .count()
}

fn texts<'a>(comments: &[Comment], source: &'a [u8]) -> Vec<&'a [u8]> {
    let mut texts: Vec<_> = comments
        .iter()
        .map(|comment| comment.text(source))
        .collect();
    texts.sort_unstable();
    texts
}

/// Finds the end of the line on which the last of `count` items ends.
fn length_of(text: &[u8], count: u32) -> Option<usize> {
    let mut left = count;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with(b"//") {
            at += memchr::memchr(b'\n', rest).unwrap_or(rest.len());
        } else if rest.starts_with(b"/*") {
            at += memchr::memmem::find(rest, b"*/")? + 2;
        } else if text[at] == b'"' {
            at += 1 + rest[1..].iter().position(|&byte| byte == b'"')? + 1;
        } else {
            if text[at] == b';' {
                left -= 1;
            }
            if left == 0 && text[at] == b'\n' {
                return Some(at);
            }
            at += 1;
        }
    }
    (left == 0).then_some(text.len())
}

/// Lists everything that the items bring in, sorted, each with its attributes and visibility.
fn names(tokens: &[Token], source: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut found = Vec::new();
    for item in tokens.split(|token| token.kind == Kind::Semi) {
        if item.is_empty() {
            continue;
        }
        let Some(at) = item.iter().position(|token| token.kind == Kind::Use) else {
            found.push(join(item, source));
            continue;
        };
        let mut prefix = join(&item[..=at], source);
        let mut reader = Reader {
            tokens: item,
            source,
            at: at + 1,
            found: &mut found,
        };
        reader.path(&mut prefix)?;
        if reader.at != item.len() {
            return None;
        }
    }
    found.sort_unstable();
    Some(found)
}

fn join(tokens: &[Token], source: &[u8]) -> Vec<u8> {
    let mut text = Vec::new();
    for token in tokens {
        text.extend_from_slice(token.text(source).trim_ascii_end());
        text.push(b' ');
    }
    text
}

struct Reader<'r> {
    tokens: &'r [Token],
    source: &'r [u8],
    at: usize,
    found: &'r mut Vec<Vec<u8>>,
}

impl Reader<'_> {
    fn path(&mut self, prefix: &mut Vec<u8>) -> Option<()> {
        let length = prefix.len();
        while let Some(token) = self.tokens.get(self.at) {
            match token.kind {
                Kind::Comma | Kind::CloseBrace => break,
                Kind::OpenBrace => {
                    self.at += 1;
                    while self.tokens.get(self.at)?.kind != Kind::CloseBrace {
                        self.path(prefix)?;
                        if self.tokens.get(self.at)?.kind == Kind::Comma {
                            self.at += 1;
                        }
                    }
                    self.at += 1;
                    prefix.truncate(length);
                    return Some(());
                }
                _ => {
                    prefix.extend_from_slice(token.text(self.source));
                    prefix.push(b' ');
                    self.at += 1;
                }
            }
        }
        self.found.push(prefix.clone());
        prefix.truncate(length);
        Some(())
    }
}
