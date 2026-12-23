use super::{
    lex::{Kind, Lexer, Token, is_space},
    statement::{End, PieceKind, Sheet},
    words,
};
use crate::Unformattable;

const CHANGED: &str =
    "the result would not have the same rules and comments, which is a bug in xfmt";

/// What a piece of text is, which decides where a space matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Context {
    Selector,
    AtRule,
    Declaration,
}

/// Checks that two style sheets have the same rules, declarations and comments in one order.
pub(super) fn same_meaning(mut before: Sheet, mut after: Sheet) -> Result<(), Unformattable> {
    loop {
        let offset = before.at;
        let is_same = match (before.next_piece()?, after.next_piece()?) {
            (None, None) => return Ok(()),
            (Some(old), Some(new)) => match (old.kind, new.kind) {
                (PieceKind::Comment, PieceKind::Comment) => old.text == new.text,
                (PieceKind::Close, PieceKind::Close) => true,
                (PieceKind::Statement(old_end), PieceKind::Statement(new_end)) => {
                    let has_block = old_end == End::Block;
                    let context = if old.text.starts_with(b"@") {
                        Context::AtRule
                    } else if has_block {
                        Context::Selector
                    } else {
                        Context::Declaration
                    };
                    has_block == (new_end == End::Block)
                        && (old.text == new.text || is_same_text(context, old.text, new.text))
                }
                _ => false,
            },
            _ => false,
        };
        if !is_same {
            return Err(Unformattable {
                offset,
                reason: CHANGED,
            });
        }
    }
}

struct Tokens<'a> {
    lexer: Lexer<'a>,
    context: Context,
    last: Option<Token>,
    /// Whether the next token is the value of an attribute, which can lack its quotes.
    is_attribute: bool,
    in_brackets: bool,
    /// How deep the next token is in `selector(...)`, where a space after a colon has a meaning.
    selector_depth: usize,
}

impl<'a> Tokens<'a> {
    fn new(context: Context, text: &'a [u8]) -> Self {
        let mut lexer = Lexer::new(text, 0, text.len());
        lexer.has_signs = context != Context::Selector;
        Self {
            lexer,
            context,
            last: None,
            is_attribute: false,
            in_brackets: false,
            selector_depth: 0,
        }
    }

    /// Returns the next token and whether a space that means something is before it.
    fn next(&mut self) -> Option<(Token, bool)> {
        let start = self.lexer;
        let mut token = self.lexer.next()?;
        if std::mem::take(&mut self.is_attribute) && token.kind != Kind::String {
            let rest = &start.source[token.start..];
            let is_end = |byte: &u8| is_space(*byte) || *byte == b']';
            let length = rest.iter().position(is_end).unwrap_or(rest.len());
            token.kind = Kind::String;
            token.end = token.start + length;
            self.lexer.at = token.end;
        }
        let text = token.text(start.source);
        let last = self.last.replace(token);
        if self.context == Context::Selector {
            match text {
                b"[" => self.in_brackets = true,
                b"]" => self.in_brackets = false,
                b"=" => self.is_attribute = self.in_brackets,
                _ => {}
            }
        }
        match token.kind {
            Kind::Open => {
                let is_selector = last.is_some_and(|last| {
                    !token.is_spaced && last.text(start.source).eq_ignore_ascii_case(b"selector")
                });
                self.selector_depth += usize::from(is_selector || self.selector_depth > 0);
            }
            Kind::Close => self.selector_depth = self.selector_depth.saturating_sub(1),
            _ => {}
        }
        let has_gap = last.is_some_and(|last| self.separates(last, token));
        Some((token, has_gap))
    }

    fn separates(&self, last: Token, next: Token) -> bool {
        let source = self.lexer.source;
        if matches!(last.kind, Kind::Comma | Kind::Open)
            || matches!(next.kind, Kind::Comma | Kind::Close | Kind::Bang)
        {
            return false;
        }
        let symbol = |token: Token| match token.kind {
            Kind::Operator => token.text(source).first().copied(),
            _ => None,
        };
        let symbols = [symbol(last), symbol(next)];
        let has = |bytes: &[u8]| symbols.iter().flatten().any(|byte| bytes.contains(byte));
        match self.context {
            Context::Selector => {
                if has(b">+~") || self.in_brackets {
                    return false;
                }
            }
            Context::AtRule => {
                let is_name = last.start == 0;
                let follows_colon = last.kind == Kind::Colon && self.selector_depth == 0;
                if follows_colon || is_name || has(b"<>=") {
                    return false;
                }
                if last.kind == Kind::Close && next.kind == Kind::Word {
                    return true;
                }
            }
            Context::Declaration => {
                if has(b"*/") || last.kind == Kind::Colon {
                    return false;
                }
                let ends_name = last.start == 0 && next.kind == Kind::Colon;
                if next.kind == Kind::Comment || ends_name {
                    return false;
                }
                if matches!(last.kind, Kind::Close | Kind::String | Kind::Url) {
                    return true;
                }
            }
        }
        next.is_spaced
    }
}

fn is_same_text(context: Context, before: &[u8], after: &[u8]) -> bool {
    let mut old = Tokens::new(context, before);
    let mut new = Tokens::new(context, after);
    let mut follows_colon = false;
    loop {
        match (old.next(), new.next()) {
            (None, None) => return true,
            (Some((old, old_gap)), Some((new, new_gap))) => {
                let is_name = old.start == 0 && context != Context::Selector;
                let ignores_case = is_name || (follows_colon && context == Context::Selector);
                let same_gap = old_gap == new_gap || (old.start == 0 && new.start == 0);
                let is_same = old.kind == new.kind
                    && is_same_token(old.kind, old.text(before), new.text(after), ignores_case);
                if !same_gap || !is_same {
                    return false;
                }
                follows_colon = old.kind == Kind::Colon;
            }
            _ => return false,
        }
    }
}

fn is_same_token(kind: Kind, old: &[u8], new: &[u8], ignores_case: bool) -> bool {
    if old == new {
        return true;
    }
    match kind {
        Kind::String => {
            let (old_inside, new_inside) = (unquoted(old), unquoted(new));
            old_inside == new_inside && !old_inside.contains(&b'"')
        }
        Kind::Url => old[4..old.len() - 1].trim_ascii() == new[4..new.len() - 1].trim_ascii(),
        Kind::Number => is_same_number(old, new),
        Kind::Hash => words::is_color(old) && old.eq_ignore_ascii_case(new),
        Kind::Bang => {
            let (old, new) = (old[1..].trim_ascii_start(), new[1..].trim_ascii_start());
            old.eq_ignore_ascii_case(new)
        }
        Kind::Word | Kind::At => {
            let may_differ = ignores_case || words::is_shared_keyword(old);
            may_differ && old.eq_ignore_ascii_case(new)
        }
        _ => false,
    }
}

fn unquoted(text: &[u8]) -> &[u8] {
    match text {
        [b'"' | b'\'', inside @ .., _] => inside,
        _ => text,
    }
}

fn is_same_number(old: &[u8], new: &[u8]) -> bool {
    let ((old, old_unit), (new, new_unit)) = (words::split_number(old), words::split_number(new));
    let value = |text| std::str::from_utf8(text).ok()?.parse::<f64>().ok();
    let has_sign = |text: &[u8]| matches!(text.first(), Some(b'+' | b'-'));
    value(old).is_some()
        && value(old) == value(new)
        && has_sign(old) == has_sign(new)
        && old_unit.eq_ignore_ascii_case(new_unit)
}
