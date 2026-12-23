use memchr::{memchr, memmem};
use xfmt_layout::write_spaces;

use super::{
    lex::Lexer,
    regions,
    token::{Kind, Token},
};
use crate::Widths;

/// The parts of a preprocessor line that are written separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parts<'a> {
    name: &'a [u8],
    /// The macro's name and the text between its parentheses.
    head: Option<(&'a [u8], &'a [u8])>,
    rest: &'a [u8],
}

/// Writes preprocessor lines, reusing its buffers between them.
#[derive(Debug, Default)]
pub(super) struct Directives {
    tokens: Vec<Token>,
    others: Vec<Token>,
}

impl Directives {
    pub fn write(
        &mut self,
        source: &[u8],
        token: Token,
        is_cpp: bool,
        widths: Widths,
        out: &mut Vec<u8>,
    ) {
        let parts = split(token.text(source));
        out.push(b'#');
        out.extend_from_slice(parts.name);
        if matches!(parts.name, b"if" | b"elif") && self.read(source, token, is_cpp) {
            return write_condition(source, &self.tokens, widths, out);
        }
        if let Some((name, parameters)) = parts.head {
            out.push(b' ');
            out.extend_from_slice(name);
            write_parameters(parameters, out);
            out.extend_from_slice(parts.rest);
        } else if !parts.rest.is_empty() {
            if !parts.name.is_empty() {
                out.push(b' ');
            }
            out.extend_from_slice(parts.rest);
        }
    }

    /// Reads a condition into tokens, unless it holds something that is not an expression.
    fn read(&mut self, source: &[u8], token: Token, is_cpp: bool) -> bool {
        read_condition(source, token, is_cpp, &mut self.tokens)
    }

    /// Whether two directives mean the same.
    pub fn is_same(
        &mut self,
        (source, token): (&[u8], Token),
        (text, written): (&[u8], Token),
        is_cpp: bool,
    ) -> bool {
        let (old, new) = (split(token.text(source)), split(written.text(text)));
        if old.name != new.name {
            return false;
        }
        if old == new {
            return true;
        }
        if let (Some(old_head), Some(new_head)) = (old.head, new.head) {
            return old_head.0 == new_head.0
                && old.rest == new.rest
                && parameters(old_head.1).eq(parameters(new_head.1));
        }
        matches!(old.name, b"if" | b"elif")
            && read_condition(source, token, is_cpp, &mut self.tokens)
            && read_condition(text, written, is_cpp, &mut self.others)
            && self.tokens.len() == self.others.len()
            && { self.tokens.iter() }
                .zip(&self.others)
                .all(|(old, new)| old.kind == new.kind && old.text(source) == new.text(text))
    }
}

fn split(text: &[u8]) -> Parts<'_> {
    let name = regions::name(text, 0);
    let after = memmem::find(text, name).unwrap_or(0).max(1) + name.len();
    let rest = &text[after..];
    let is_doubled = name.is_empty() && rest.trim_ascii_start().starts_with(b"#");
    if is_doubled || name.first().is_some_and(u8::is_ascii_digit) {
        return Parts {
            name: b"",
            head: None,
            rest: &text[1..],
        };
    }
    if name == b"define"
        && let Some((name, parameters, rest)) = macro_head(rest.trim_ascii_start())
    {
        return Parts {
            name: b"define",
            head: Some((name, parameters)),
            rest,
        };
    }
    Parts {
        name,
        head: None,
        rest: rest.trim_ascii_start(),
    }
}

fn macro_head(text: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let length = text.iter().position(|&byte| !super::lex::is_word(byte))?;
    let inside = text[length..].strip_prefix(b"(")?;
    let close = memchr(b')', inside)?;
    let parameters = &inside[..close];
    let is_simple = memchr::memchr3(b'/', b'\\', b'(', parameters).is_none();
    (length > 0 && is_simple).then(|| (&text[..length], parameters, &inside[close + 1..]))
}

fn parameters(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|&byte| byte == b',').map(<[u8]>::trim_ascii)
}

fn write_parameters(text: &[u8], out: &mut Vec<u8>) {
    out.push(b'(');
    for (index, parameter) in parameters(text).enumerate() {
        if index > 0 {
            out.extend_from_slice(b", ");
        }
        out.extend_from_slice(parameter);
    }
    out.push(b')');
}

fn read_condition(source: &[u8], token: Token, is_cpp: bool, tokens: &mut Vec<Token>) -> bool {
    let text = token.text(source);
    tokens.clear();
    if memmem::find(text, b"__has_").is_some() {
        return false;
    }
    let (start, end) = (token.start as usize, token.end as usize);
    let name = regions::name(text, 0);
    let after = memmem::find(text, name).unwrap_or(0) + name.len();
    let mut lexer = Lexer::directive(source, start + after, end, is_cpp);
    if lexer.run(tokens).is_err() || tokens.iter().any(|token| token.kind == Kind::LineComment) {
        return false;
    }
    tokens.pop();
    let mut depth = 0i32;
    let is_ordered = tokens.iter().all(|token| {
        depth += depth_change(token.kind);
        depth >= 0
    });
    is_ordered && depth == 0 && !tokens.is_empty()
}

fn depth_change(kind: Kind) -> i32 {
    match kind {
        Kind::OpenParen => 1,
        Kind::CloseParen => -1,
        _ => 0,
    }
}

fn write_condition(source: &[u8], tokens: &[Token], widths: Widths, out: &mut Vec<u8>) {
    let line = memchr::memrchr(b'\n', out).map_or(0, |newline| newline + 1);
    let start = out.len();
    write_piece(source, tokens, out);
    if out.len() - line > widths.line {
        out.truncate(start);
        write_broken_condition(source, tokens, widths, out);
    }
}

/// Writes a condition with a line for each operand of its loosest operator.
fn write_broken_condition(source: &[u8], tokens: &[Token], widths: Widths, out: &mut Vec<u8>) {
    let mut depth = 0;
    let mut has_or = false;
    for token in tokens {
        depth += depth_change(token.kind);
        has_or |= depth == 0 && token.kind == Kind::OrOr;
    }
    let splits = if has_or { Kind::OrOr } else { Kind::AndAnd };
    let mut first = 0;
    for (at, token) in tokens.iter().enumerate() {
        depth += depth_change(token.kind);
        if depth == 0 && token.kind == splits && at > first {
            write_piece(source, &tokens[first..at], out);
            out.extend_from_slice(b" \\\n");
            write_spaces(out, widths.indent - 1);
            first = at;
        }
    }
    write_piece(source, &tokens[first..], out);
}

fn write_piece(source: &[u8], tokens: &[Token], out: &mut Vec<u8>) {
    let mut is_unary = false;
    let mut before = Kind::End;
    let mut end = 0;
    for token in tokens {
        let is_shift = token.kind == Kind::Greater && before == token.kind && end == token.start;
        end = token.end;
        let is_tight = is_unary
            || is_shift
            || before == Kind::OpenParen
            || matches!(token.kind, Kind::CloseParen | Kind::Comma)
            || token.kind == Kind::OpenParen && before == Kind::Name;
        if !is_tight {
            out.push(b' ');
        }
        out.extend_from_slice(token.text(source));
        is_unary = match token.kind {
            Kind::Not | Kind::Tilde => true,
            Kind::Plus | Kind::Minus => {
                matches!(before, Kind::End | Kind::OpenParen | Kind::Comma) || is_operator(before)
            }
            _ => false,
        };
        before = token.kind;
    }
}

fn is_operator(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::OrOr
            | Kind::AndAnd
            | Kind::Or
            | Kind::Xor
            | Kind::And
            | Kind::Equality
            | Kind::Less
            | Kind::Greater
            | Kind::Relation
            | Kind::ShiftLeft
            | Kind::Plus
            | Kind::Minus
            | Kind::Star
            | Kind::Slash
            | Kind::Percent
            | Kind::Question
            | Kind::Colon
    )
}
