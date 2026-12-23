use memchr::{memchr, memchr2, memmem};

use super::{parse::Parser, token::Kind};
use crate::Unformattable;

const UNCLOSED: &str = "a quote or a bracket is never closed";

/// The parts of a word that no layout may touch. Each method starts at the opening character and
/// ends after the closing one.
impl Parser<'_> {
    pub(super) fn single_quoted(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        let rest = &self.source[start + 1..];
        let Some(end) = memchr(b'\'', rest) else {
            return self.fail(UNCLOSED);
        };
        self.at = start + end + 2;
        Ok(())
    }

    /// Reads `$'...'`, where a backslash can escape the quote. A shell without that syntax ends the
    /// text elsewhere.
    fn ansi_quoted(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        self.at += 1;
        while let Some(byte) = self.peek() {
            match byte {
                b'\\' if self.peek_at(1) == Some(b'\'') && self.is_posix => {
                    return self.fail("`$'\\''` means something else in a script for `sh`");
                }
                b'\\' => self.at += 2,
                b'\'' => {
                    self.at += 1;
                    return Ok(());
                }
                _ => self.at += 1,
            }
        }
        self.at = start;
        self.fail(UNCLOSED)
    }

    pub(super) fn double_quoted(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        self.at += 1;
        loop {
            let rest = self.source.get(self.at..).unwrap_or_default();
            let quote_or_escape = rest
                .iter()
                .position(|byte| matches!(byte, b'"' | b'\\' | b'$' | b'`'));
            let Some(offset) = quote_or_escape else {
                self.at = start;
                return self.fail(UNCLOSED);
            };
            self.at += offset;
            match rest[offset] {
                b'"' => {
                    self.at += 1;
                    return Ok(());
                }
                b'\\' => self.at += 2,
                b'`' => self.backquoted()?,
                _ => self.quoted_dollar(true)?,
            }
        }
    }

    /// Reads a word's double quotes. The layout of the commands in them is the author's, except
    /// when xfmt is compared with shfmt, which changes it.
    pub(super) fn double_quoted_piece(&mut self, start: usize) -> Result<usize, Unformattable> {
        if self.keeps_groups || self.quotes > 0 {
            self.double_quoted()?;
            return Ok(start);
        }
        let mut start = start;
        self.at += 1;
        loop {
            match self.peek() {
                None => return self.fail(UNCLOSED),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(start);
                }
                Some(b'\\') => self.at += 2,
                Some(b'`') => {
                    self.piece(start, true)?;
                    start = self.at;
                    if self.backquoted_commands()? {
                        self.glue();
                        start = self.at;
                    }
                }
                Some(b'$') if self.at_command_substitution() => {
                    self.piece(start, true)?;
                    self.substitution()?;
                    self.glue();
                    start = self.at;
                }
                Some(b'$') if self.starts_with(b"$((") => {
                    self.piece(start, true)?;
                    start = self.at;
                    self.expansion(true)?;
                    self.expansion_piece(start);
                    start = self.at;
                }
                Some(b'$') => self.expansion(true)?,
                _ => self.at += 1,
            }
        }
    }

    pub(super) fn backquoted(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        self.at += 1;
        loop {
            let rest = self.source.get(self.at..).unwrap_or_default();
            let Some(offset) = memchr2(b'`', b'\\', rest) else {
                self.at = start;
                return self.fail(UNCLOSED);
            };
            self.at += offset + 1;
            if rest[offset] == b'`' {
                return Ok(());
            }
            self.at += 1;
        }
    }

    /// Reads the commands in backquotes, or returns `false` after skipping them if `$(...)` might
    /// read them differently.
    pub(super) fn backquoted_commands(&mut self) -> Result<bool, Unformattable> {
        let start = self.at;
        self.backquoted()?;
        let end = self.at - 1;
        let text = &self.source[start + 1..end];
        let has = |part: &[u8]| memmem::find(text, part).is_some();
        let has_escape = text
            .windows(2)
            .any(|pair| matches!(pair, [b'\\', b'\\' | b'$' | b'`' | b'"']));
        let has_comment = text.first() == Some(&b'#')
            || text
                .windows(2)
                .any(|pair| matches!(pair, [b' ' | b'\t' | b'\n' | b';' | b'(', b'#']));
        let is_empty = text.trim_ascii().is_empty();
        let follows_dollar = start > 0 && self.source[start - 1] == b'$';
        if is_empty || follows_dollar || has_escape || has_comment || has(b"<<") || has(b"case") {
            return Ok(false);
        }
        let source = self.source;
        self.source = &source[..end];
        self.enter()?;
        self.at = start;
        let open = self.push(Kind::SubstitutionOpen, 1);
        let block = self.commands()?;
        if self.at < end {
            return self.fail("a keyword or a bracket has nothing to close");
        }
        self.source = source;
        self.close_group(open, &block, Kind::SubstitutionClose);
        self.leave();
        Ok(true)
    }

    /// Reads an expansion that is part of a text, and the commands in it without laying them out.
    pub(super) fn quoted_dollar(&mut self, in_double_quotes: bool) -> Result<(), Unformattable> {
        if self.at_command_substitution() {
            return self.quoted_substitution();
        }
        self.expansion(in_double_quotes)
    }

    /// Whether a `$(` starts here that isn't the start of `$((...))`.
    pub(super) fn at_command_substitution(&self) -> bool {
        let rest = &self.source[self.at..];
        rest.starts_with(b"$(") && !(rest.starts_with(b"$((") && self.is_arithmetic(self.at + 1))
    }

    /// Reads any `$` that isn't a command substitution.
    pub(super) fn expansion(&mut self, in_double_quotes: bool) -> Result<(), Unformattable> {
        match self.peek_at(1) {
            Some(b'(') => {
                self.at += 1;
                self.brackets(b'(', b')')
            }
            Some(b'{') => self.parameter(in_double_quotes),
            Some(b'[') => {
                self.at += 1;
                self.brackets(b'[', b']')
            }
            Some(b'\'') if !in_double_quotes => {
                self.at += 1;
                self.ansi_quoted()
            }
            Some(b'"') if !in_double_quotes => {
                self.at += 1;
                self.double_quoted()
            }
            Some(b'$' | b'#' | b'?' | b'!' | b'*' | b'@' | b'-') => {
                self.at += 2;
                Ok(())
            }
            _ => {
                self.at += 1;
                Ok(())
            }
        }
    }

    /// Reads `${...}`.
    fn parameter(&mut self, in_double_quotes: bool) -> Result<(), Unformattable> {
        let start = self.at;
        self.enter()?;
        self.at += 2;
        if matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'|')) {
            return self.fail("`${ ...; }` runs commands, which xfmt cannot read yet");
        }
        if self.peek() == Some(b'#') && self.peek_at(1) != Some(b'}') {
            self.at += 1;
        }
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'!' | b'@'))
        {
            self.at += 1;
        }
        if self.peek() == Some(b'[') {
            self.brackets(b'[', b']')?;
        }
        let has_pattern = matches!(self.peek(), Some(b'#' | b'%' | b'/' | b'^' | b','));
        let quotes_text = has_pattern || !in_double_quotes;
        while let Some(byte) = self.peek() {
            match byte {
                b'}' => {
                    self.at += 1;
                    self.leave();
                    return Ok(());
                }
                b'\\' => self.at += 2,
                b'\'' if quotes_text => self.single_quoted()?,
                b'"' => self.double_quoted()?,
                b'`' => self.backquoted()?,
                b'$' => self.quoted_dollar(!quotes_text)?,
                _ => self.at += 1,
            }
        }
        self.at = start;
        self.fail(UNCLOSED)
    }

    /// Reads text up to the bracket that closes the one here.
    pub(super) fn brackets(&mut self, open: u8, close: u8) -> Result<(), Unformattable> {
        let start = self.at;
        self.enter()?;
        let mut depth = 0usize;
        while let Some(byte) = self.peek() {
            match byte {
                b'\\' => self.at += 2,
                b'\'' => self.single_quoted()?,
                b'"' => self.double_quoted()?,
                b'`' => self.backquoted()?,
                b'$' => self.quoted_dollar(false)?,
                _ => {
                    self.at += 1;
                    depth += usize::from(byte == open);
                    if byte == close {
                        depth -= 1;
                        if depth == 0 {
                            self.leave();
                            return Ok(());
                        }
                    }
                }
            }
        }
        self.at = start;
        self.fail(UNCLOSED)
    }

    /// Whether the `((` at an offset closes with `))`, so that it isn't a subshell in a subshell.
    pub(super) fn is_arithmetic(&self, at: usize) -> bool {
        let mut depth = 0usize;
        let mut at = at;
        while let Some(&byte) = self.source.get(at) {
            match byte {
                b'\\' => at += 1,
                b'\'' | b'"' => match memchr(byte, &self.source[at + 1..]) {
                    Some(length) => at += length + 1,
                    None => return false,
                },
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 1 {
                        return self.source.get(at + 1) == Some(&b')');
                    }
                }
                _ => {}
            }
            at += 1;
        }
        false
    }

    /// Reads a command or process substitution, whose first character is already behind.
    pub(super) fn substitution(&mut self) -> Result<(), Unformattable> {
        self.enter()?;
        let start = self.at;
        self.at += 2;
        let outer = std::mem::take(&mut self.heredocs);
        let first_line = self.line_breaks;
        let open = self.push_from(Kind::SubstitutionOpen, start);
        let block = self.commands()?;
        if self.peek() != Some(b')') {
            return self.fail("a `$(` is never closed");
        }
        if !self.heredocs.is_empty() {
            return self.fail("a here-document starts after the bracket around it closes");
        }
        if !outer.is_empty() && self.line_breaks != first_line {
            return self.fail("a command with a line break stands before the here-document");
        }
        self.heredocs = outer;
        self.close_group(open, &block, Kind::SubstitutionClose);
        self.leave();
        Ok(())
    }
}
