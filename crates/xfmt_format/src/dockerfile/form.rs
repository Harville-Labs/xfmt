use super::{
    read::Instruction,
    words::{Quoting, separates, words},
};
use crate::shell;

/// What may change in an instruction without changing the build.
#[derive(Debug)]
pub(super) struct Form {
    /// The text after the keyword, as the build reads it.
    pub(super) text: Vec<u8>,
    /// Where the spaces of the text only separate words, or `None` if every space may matter.
    pub(super) separators: Option<Vec<bool>>,
    /// Up to where one space is written between two words. After it, an author may line them up.
    pub(super) plain_until: usize,
    /// Where the list of `CMD ["a", "b"]` starts.
    pub(super) list: Option<usize>,
    /// The words to write in uppercase.
    pub(super) keywords: Vec<(usize, usize)>,
}

impl Form {
    pub(super) fn of(
        instruction: &Instruction,
        source: &[u8],
        escape: u8,
        is_posix: bool,
        script: &mut shell::Script,
    ) -> Self {
        let text = instruction.joined(source);
        let mut keyword = instruction.keyword;
        let mut keywords = Vec::new();
        let mut at = start_of_word(&text, 0);
        if keyword == b"ONBUILD" {
            let end = end_of_word(&text, at);
            keyword = inner_keyword(&text[at..end]);
            keywords.extend((!keyword.is_empty()).then_some((at, end)));
            at = start_of_word(&text, end);
        }
        let flags = at;
        while text[at..].starts_with(b"--") {
            let length = words(&text[at..]).next().map_or(0, <[u8]>::len);
            at = start_of_word(&text, at + length);
        }
        if keyword == b"FROM" {
            let alias = start_of_word(&text, end_of_word(&text, at));
            let end = end_of_word(&text, alias);
            if text[alias..end].eq_ignore_ascii_case(b"as") {
                keywords.push((alias, end));
            }
        }
        if keyword == b"HEALTHCHECK" {
            let end = end_of_word(&text, at);
            let word = text[at..end].to_ascii_uppercase();
            if matches!(&word[..], b"CMD" | b"NONE") {
                keywords.push((at, end));
                at = start_of_word(&text, end);
            }
        }
        let takes_list = !matches!(keyword, b"ENV" | b"LABEL" | b"ARG" | b"FROM");
        let list = (takes_list && is_list(&text[at..])).then_some(at);
        let command = &text[at..];
        let has_heredoc = instruction.body.end > instruction.body.start;
        let quoting = match keyword {
            _ if list.is_some() => Some(Quoting::Json),
            b"FROM" | b"COPY" | b"ADD" | b"EXPOSE" | b"VOLUME" => Some(Quoting::Never),
            b"ARG" => Some(Quoting::Pairs(escape)),
            b"ENV" | b"LABEL" => {
                let has_pair = words(command)
                    .next()
                    .is_some_and(|word| word.contains(&b'='));
                has_pair.then_some(Quoting::Pairs(escape))
            }
            b"RUN" | b"CMD" | b"ENTRYPOINT" | b"HEALTHCHECK" => {
                let is_read = is_posix && (has_heredoc || script.read(command).is_ok());
                is_read.then_some(Quoting::Shell)
            }
            _ => None,
        };
        let has_quotes = text[flags..]
            .iter()
            .any(|byte| matches!(byte, b'"' | b'\''));
        let separators = quoting.and_then(|quoting| {
            let mut result = separates(&text[..at], Quoting::Pairs(escape))?;
            result.truncate(at);
            result.extend(separates(command, quoting)?);
            Some(result)
        });
        Self {
            plain_until: if separators.is_none() {
                0
            } else if quoting == Some(Quoting::Never) && !has_quotes {
                text.len()
            } else {
                at
            },
            separators,
            list,
            keywords,
            text,
        }
    }

    /// The text with one space wherever the number of spaces doesn't matter.
    pub(super) fn plain(&self) -> Vec<u8> {
        let mut text = self.text.clone();
        for &(start, end) in &self.keywords {
            text[start..end].make_ascii_uppercase();
        }
        let Some(separators) = &self.separators else {
            return text.trim_ascii().to_vec();
        };
        let mut out: Vec<u8> = Vec::with_capacity(text.len());
        for (at, (&byte, &separates)) in text.iter().zip(separators).enumerate() {
            let is_space = separates && matches!(byte, b' ' | b'\t');
            let is_in_list = self.list.is_some_and(|start| at >= start);
            if !is_space {
                out.push(byte);
            } else if !is_in_list && out.last().is_some_and(|&last| last != b' ') {
                out.push(b' ');
            }
        }
        out.trim_ascii().to_vec()
    }
}

fn start_of_word(text: &[u8], from: usize) -> usize {
    let spaces = text[from..].iter();
    from + spaces.take_while(|byte| byte.is_ascii_whitespace()).count()
}

fn end_of_word(text: &[u8], from: usize) -> usize {
    let word = text[from..].iter();
    from + word.take_while(|byte| !byte.is_ascii_whitespace()).count()
}

fn inner_keyword(word: &[u8]) -> &'static [u8] {
    const INNER: &[&[u8]] = &[
        b"ADD",
        b"ARG",
        b"CMD",
        b"COPY",
        b"ENTRYPOINT",
        b"ENV",
        b"EXPOSE",
        b"HEALTHCHECK",
        b"LABEL",
        b"RUN",
        b"SHELL",
        b"STOPSIGNAL",
        b"USER",
        b"VOLUME",
        b"WORKDIR",
    ];
    let mut known = INNER.iter().copied();
    known
        .find(|known| word.eq_ignore_ascii_case(known))
        .unwrap_or_default()
}

/// Whether a text is a JSON list of strings, which the build reads as such.
pub fn is_list(text: &[u8]) -> bool {
    let Some(mut rest) = text.trim_ascii().strip_prefix(b"[") else {
        return false;
    };
    let mut is_first = true;
    loop {
        rest = rest.trim_ascii_start();
        if is_first && rest == b"]" {
            return true;
        }
        is_first = false;
        let Some(end) = string_end(rest) else {
            return false;
        };
        rest = rest[end..].trim_ascii_start();
        match rest {
            b"]" => return true,
            [b',', after @ ..] => rest = after,
            _ => return false,
        }
    }
}

fn string_end(text: &[u8]) -> Option<usize> {
    if text.first() != Some(&b'"') {
        return None;
    }
    let mut at = 1;
    loop {
        match *text.get(at)? {
            b'"' => return Some(at + 1),
            b'\\' => {
                let escape = text.get(at + 1)?;
                if !b"\"\\/bfnrtu".contains(escape) {
                    return None;
                }
                at += 2;
            }
            0..=0x1f => return None,
            _ => at += 1,
        }
    }
}
