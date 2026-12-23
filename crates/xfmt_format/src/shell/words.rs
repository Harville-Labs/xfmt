use memchr::memchr;

use super::{
    TEMPLATE,
    parse::{Heredoc, Parser},
    token::{Kind, Token},
};
use crate::Unformattable;

const REDIRECTS: &[&[u8]] = &[
    b"&>>", b"&>", b"<<<", b"<<-", b"<<", b"<&", b"<>", b"<", b">>", b">&", b">|", b">",
];

static IS_PLAIN: [bool; 256] = plain_bytes();

const fn plain_bytes() -> [bool; 256] {
    let mut plain = [true; 256];
    let special = b" \t\n;&|()<>\\'\"$`";
    let mut index = 0;
    while index < special.len() {
        plain[special[index] as usize] = false;
        index += 1;
    }
    plain
}

impl Parser<'_> {
    /// Returns the word here if it could be a keyword.
    pub(super) fn reserved(&self) -> &[u8] {
        let rest = self.source.get(self.at..).unwrap_or_default();
        let is_letter = |byte: &u8| {
            byte.is_ascii_lowercase() || matches!(byte, b'{' | b'}' | b'!' | b'[' | b']')
        };
        let length = rest.iter().take_while(|byte| is_letter(byte)).count();
        let ends = match rest.get(length) {
            None | Some(b' ' | b'\t' | b'\n' | b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>') => {
                true
            }
            Some(b'\\') => rest.get(length + 1) == Some(&b'\n'),
            _ => false,
        };
        if ends { &rest[..length] } else { b"" }
    }

    pub(super) fn at_end_of_word(&self) -> bool {
        match self.peek() {
            None | Some(b'\n' | b';' | b'&' | b'|' | b'(' | b')' | b'#') => true,
            Some(b'<' | b'>') => self.peek_at(1) != Some(b'('),
            _ => false,
        }
    }

    pub(super) fn word(&mut self) -> Result<(), Unformattable> {
        self.word_from(self.at)
    }

    /// Reads the rest of a word that starts at an offset.
    pub(super) fn word_from(&mut self, start: usize) -> Result<(), Unformattable> {
        let first = self.at;
        let mut start = start;
        let mut has_line_break = false;
        loop {
            while self.peek().is_some_and(|byte| IS_PLAIN[usize::from(byte)]) {
                self.at += 1;
            }
            match self.peek() {
                Some(b'\\') => match self.peek_at(1) {
                    None => return self.fail("the last line ends with a backslash"),
                    Some(b'\n') => {
                        let ends = matches!(self.peek_at(2), None | Some(b' ' | b'\t' | b'\n'));
                        if ends || self.at == first {
                            break;
                        }
                        self.at += 2;
                        has_line_break = true;
                        if self.at_end_of_word() && self.peek() != Some(b'#') {
                            return self.fail("a backslash splits an operator from its word");
                        }
                    }
                    Some(_) => self.at += 2,
                },
                Some(b'\'') => {
                    self.single_quoted()?;
                    has_line_break = true;
                }
                Some(b'"') => {
                    start = self.double_quoted_piece(start)?;
                    has_line_break = true;
                }
                Some(b'`') => {
                    self.piece(start, has_line_break)?;
                    start = self.at;
                    if self.backquoted_commands()? {
                        self.glue();
                        (start, has_line_break) = (self.at, false);
                    } else {
                        has_line_break = true;
                    }
                }
                Some(b'$') if self.at_command_substitution() => {
                    self.piece(start, has_line_break)?;
                    self.substitution()?;
                    self.glue();
                    (start, has_line_break) = (self.at, false);
                }
                Some(b'$') if self.starts_with(b"$((") => {
                    self.piece(start, has_line_break)?;
                    start = self.at;
                    self.expansion(false)?;
                    self.expansion_piece(start);
                    (start, has_line_break) = (self.at, false);
                }
                Some(b'$') => {
                    self.expansion(false)?;
                    has_line_break = true;
                }
                Some(b'<' | b'>') if self.peek_at(1) == Some(b'(') => {
                    self.piece(start, has_line_break)?;
                    self.substitution()?;
                    self.glue();
                    (start, has_line_break) = (self.at, false);
                }
                Some(b'(') if self.at > start && self.is_after_pattern_sign() => {
                    self.brackets(b'(', b')')?;
                    has_line_break = true;
                }
                _ => break,
            }
        }
        if self.at == first {
            return self.fail("a word is missing");
        }
        self.piece(start, has_line_break)?;
        self.unglue();
        Ok(())
    }

    fn is_after_pattern_sign(&self) -> bool {
        let is_function = self.starts_with(b"()");
        !is_function && matches!(self.source[self.at - 1], b'?' | b'*' | b'+' | b'@' | b'!')
    }

    /// Adds the part of a word between an offset and the current position.
    pub(super) fn piece(
        &mut self,
        start: usize,
        may_have_line_break: bool,
    ) -> Result<(), Unformattable> {
        let text = &self.source[start..self.at];
        if text.is_empty() {
            return Ok(());
        }
        if is_template(text) {
            self.at = start;
            return self.fail(TEMPLATE);
        }
        let has_line_break = may_have_line_break && memchr(b'\n', text).is_some();
        if has_line_break && !self.heredocs.is_empty() {
            return self.fail("a text with a line break stands before the here-document");
        }
        let index = self.push_from(Kind::Word, start);
        if has_line_break {
            self.mark(index, Token::MULTILINE);
        }
        self.glue();
        Ok(())
    }

    pub(super) fn expansion_piece(&mut self, start: usize) {
        let index = self.push_from(Kind::ArithmeticExpansion, start);
        if self.source[start..self.at].contains(&b'\n') {
            self.mark(index, Token::MULTILINE);
        }
        self.glue();
    }

    /// Returns the length of the operator here with its file descriptor, and of the latter.
    fn redirect_length(&self) -> Option<(usize, usize)> {
        let rest = self.source.get(self.at..)?;
        let descriptor = match rest.first()? {
            b'{' => {
                let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
                let name = rest[1..].iter().take_while(|byte| is_name(byte)).count();
                if name == 0 || rest.get(name + 1) != Some(&b'}') {
                    return None;
                }
                name + 2
            }
            b'0'..=b'9' => rest.iter().take_while(|byte| byte.is_ascii_digit()).count(),
            b'<' | b'>' | b'&' => 0,
            _ => return None,
        };
        let rest = &rest[descriptor..];
        if matches!(rest, [b'<' | b'>', b'(', ..])
            || (descriptor > 0 && rest.first() == Some(&b'&'))
        {
            return None;
        }
        let operator = REDIRECTS
            .iter()
            .find(|operator| rest.starts_with(operator))?;
        Some((descriptor + operator.len(), descriptor))
    }

    pub(super) fn at_redirect(&self) -> bool {
        self.redirect_length().is_some()
    }

    pub(super) fn redirect(&mut self) -> Result<(), Unformattable> {
        let Some((length, descriptor)) = self.redirect_length() else {
            return self.fail("a redirection is missing");
        };
        let operator = &self.source[self.at + descriptor..self.at + length];
        let strips_tabs = operator == b"<<-";
        let is_heredoc = strips_tabs || operator == b"<<";
        let kind = if is_heredoc {
            Kind::HeredocRedirect
        } else {
            Kind::Redirect
        };
        self.push(kind, length);
        self.gap();
        if self.at_end_of_word() {
            return self.fail("a redirection has no target");
        }
        let start = self.at;
        self.word()?;
        if is_heredoc {
            let word = &self.source[start..self.at];
            if word.iter().any(|byte| matches!(byte, b'$' | b'`' | b'\n')) {
                self.at = start;
                return self.fail("the word that ends this here-document is hard to tell");
            }
            let is_quote = |byte: &u8| matches!(byte, b'"' | b'\'' | b'\\');
            self.heredocs.push(Heredoc {
                end: word
                    .iter()
                    .filter(|byte| !is_quote(byte))
                    .copied()
                    .collect(),
                strips_tabs,
                is_quoted: word.iter().any(is_quote),
            });
        }
        Ok(())
    }

    /// Reads assignments, words and redirections up to the end of the command.
    pub(super) fn simple_command(&mut self) -> Result<(), Unformattable> {
        let mut words = 0;
        loop {
            self.gap();
            if self.at_redirect() {
                self.redirect()?;
                words += 1;
                continue;
            }
            if self.at_end_of_word() {
                break;
            }
            let start = self.at;
            let name = self.assigned_name()?;
            if name > 0 && self.source.get(start + name) == Some(&b'(') {
                self.at = start + name;
                self.push_from(Kind::Word, start);
                self.glue();
                self.array()?;
            } else {
                self.word()?;
                if words == 0 {
                    let word = &self.source[start..self.at];
                    let is_joined =
                        memchr(b'\\', word).is_some_and(|at| word.get(at + 1) == Some(&b'\n'));
                    if is_joined && name == 0 {
                        self.at = start;
                        return self.fail("a backslash splits the name of a command");
                    }
                    self.gap();
                    if self.peek() == Some(b'(') {
                        return self.function_body();
                    }
                }
            }
            words += 1;
        }
        if words == 0 {
            return self.fail("a command is missing");
        }
        Ok(())
    }

    /// Returns the length of `name=`, `name+=` or `name[index]=` here, or 0, without moving on.
    fn assigned_name(&mut self) -> Result<usize, Unformattable> {
        let start = self.at;
        let rest = &self.source[start..];
        let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
        let length = rest.iter().take_while(|byte| is_name(byte)).count();
        if length == 0 || rest[0].is_ascii_digit() {
            return Ok(0);
        }
        let mut end = start + length;
        if rest.get(length) == Some(&b'[') && self.closes_on_this_line(end) {
            self.at = end;
            let quoted = self.quoted.len();
            self.brackets(b'[', b']')?;
            self.quoted.truncate(quoted);
            end = self.at;
            self.at = start;
        }
        Ok(match self.source.get(end..) {
            Some([b'=', ..]) => end + 1 - start,
            Some([b'+', b'=', ..]) => end + 2 - start,
            _ => 0,
        })
    }

    fn closes_on_this_line(&mut self, at: usize) -> bool {
        if at < self.unclosed_until {
            return false;
        }
        let rest = &self.source[at..];
        let line = memchr(b'\n', rest).unwrap_or(rest.len());
        let closes = memchr::memrchr(b']', &rest[..line]).is_some();
        if !closes {
            self.unclosed_until = at + line;
        }
        closes
    }

    fn array(&mut self) -> Result<(), Unformattable> {
        self.enter()?;
        self.push(Kind::ArrayOpen, 1);
        loop {
            self.lines()?;
            let start = self.at;
            match self.peek() {
                Some(b')') => break,
                Some(b'[') if self.closes_on_this_line(start) => {
                    let quoted = self.quoted.len();
                    self.brackets(b'[', b']')?;
                    if !matches!(self.peek(), Some(b'=' | b'+')) {
                        self.at = start;
                        self.quoted.truncate(quoted);
                    }
                    self.word_from(start)?;
                }
                _ if self.at_end_of_word() => return self.fail("an array is never closed"),
                _ => self.word()?,
            }
        }
        self.push(Kind::ArrayClose, 1);
        self.leave();
        Ok(())
    }
}

fn is_template(text: &[u8]) -> bool {
    matches!(
        text,
        [b'{', b'{', b' ' | b'-' | b'.' | b'#' | b'%' | b'}', ..] | [b'{', b'%', ..]
    ) || text == b"{{"
}
