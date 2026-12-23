use memchr::{memchr3, memmem::find, memrchr};

use super::pattern::Texts;

/// The parts of a string as the source writes it.
pub(super) struct Quoted<'a> {
    pub(super) prefix: &'a [u8],
    pub(super) is_template: bool,
    pub(super) content: &'a [u8],
}

impl<'a> Quoted<'a> {
    pub(super) fn read(text: &'a [u8]) -> Option<Self> {
        let open = memchr3(b'"', b'\'', b'`', text)?;
        let quote = text[open];
        let quoted = &text[open..=memrchr(quote, text)?];
        let is_triple = quoted.len() >= 6 && quoted.starts_with(&[quote; 3]);
        let length = if is_triple { 3 } else { 1 };
        Some(Self {
            prefix: &text[..open],
            is_template: quote == b'`',
            content: quoted.get(length..quoted.len().checked_sub(length)?)?,
        })
    }
}

impl Texts {
    /// Quotes stand for a string of any kind. A prefix or backticks ask for that kind.
    pub(super) fn match_string(&self, quoted: &Quoted) -> bool {
        let has = |letter| {
            quoted
                .prefix
                .iter()
                .any(|byte| byte.eq_ignore_ascii_case(letter))
        };
        (quoted.is_template || !self.is_template)
            && self.prefix.iter().all(has)
            && self.match_content(quoted.content)
    }

    fn match_content(&self, content: &[u8]) -> bool {
        let Some((first, rest)) = self.parts.split_first() else {
            return false;
        };
        let Some((last, middle)) = rest.split_last() else {
            return content == &**first;
        };
        let Some(mut content) = content.strip_prefix(&**first) else {
            return false;
        };
        for part in middle {
            let Some(at) = find(content, part) else {
                return false;
            };
            content = &content[at + part.len()..];
        }
        content.ends_with(last)
    }
}
