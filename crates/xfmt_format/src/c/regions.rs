use memchr::{memchr, memmem};

use super::{
    lex::{Lexer, is_word, problem, push},
    token::{Kind, Token},
};
use crate::Unformattable;

/// Reads a preprocessor line, and the lines after it that can never be compiled.
pub(super) fn directive(
    lexer: &mut Lexer,
    tokens: &mut Vec<Token>,
    newlines: u8,
) -> Result<(), Unformattable> {
    let start = lexer.at;
    let name = name(lexer.source, start);
    let (end, line_end) = directive_end(lexer, start, !holds_code(name))?;
    let kind = match name {
        b"if" | b"ifdef" | b"ifndef" => Kind::IfDirective,
        b"elif" | b"elifdef" | b"elifndef" | b"else" => Kind::ElseDirective,
        b"endif" => Kind::EndDirective,
        _ => Kind::Directive,
    };
    push(tokens, kind, start, end, newlines);
    if end < line_end {
        let comment = end + spaces(&lexer.source[end..line_end]);
        let is_line = lexer.source[comment + 1] == b'/';
        let kind = if is_line {
            Kind::LineComment
        } else {
            Kind::BlockComment
        };
        push(tokens, kind, comment, line_end, 0);
    }
    lexer.at = line_end;
    let is_dropped = match name {
        b"if" => {
            let condition = condition(&lexer.source[start..end]);
            lexer.conditions.push(matches!(condition, b"1" | b"true"));
            matches!(condition, b"0" | b"false")
        }
        b"ifdef" | b"ifndef" => {
            lexer.conditions.push(false);
            false
        }
        b"else" | b"elif" => lexer.conditions.last().is_some_and(|&is_taken| is_taken),
        b"endif" => {
            lexer.conditions.pop();
            false
        }
        _ => false,
    };
    if is_dropped {
        let resume = branch_end(lexer.source, lexer.at);
        skip_lines(lexer, tokens, resume, Kind::Skipped);
    }
    Ok(())
}

/// Whether everything on the directive's line is code or a comment, and so can be spaced.
pub(super) fn holds_code(name: &[u8]) -> bool {
    matches!(
        name,
        b"if"
            | b"ifdef"
            | b"ifndef"
            | b"elif"
            | b"elifdef"
            | b"elifndef"
            | b"else"
            | b"endif"
            | b"include"
            | b"include_next"
            | b"import"
            | b"undef"
    )
}

pub(super) fn name(source: &[u8], hash: usize) -> &[u8] {
    let start = hash + 1 + spaces(&source[hash + 1..]);
    let is_part = |byte: &&u8| is_word(**byte);
    let length = source[start..].iter().take_while(is_part).count();
    &source[start..start + length]
}

fn condition(directive: &[u8]) -> &[u8] {
    memmem::find(directive, b"if").map_or(&[], |at| directive[at + 2..].trim_ascii())
}

fn spaces(text: &[u8]) -> usize {
    let is_space = |byte: &&u8| matches!(byte, b' ' | b'\t');
    text.iter().take_while(is_space).count()
}

/// Returns where the directive's own text ends and where its last line ends.
fn directive_end(
    lexer: &Lexer,
    start: usize,
    keeps_comments: bool,
) -> Result<(usize, usize), Unformattable> {
    let source = lexer.source;
    let trimmed = |end: usize| start + source[start..end].trim_ascii_end().len();
    let mut at = start;
    while at < lexer.end {
        match source[at] {
            b'\n' => return Ok((trimmed(at), trimmed(at))),
            b'\\' => at += 2,
            b'/' if lexer.byte(at + 1) == b'/' => {
                let end = trimmed(lexer.line_comment_end(at));
                return Ok((if keeps_comments { end } else { trimmed(at) }, end));
            }
            b'/' if lexer.byte(at + 1) == b'*' => {
                let close = memmem::find(&source[at + 2..], b"*/")
                    .ok_or_else(|| problem(at, "a comment is never closed"))?;
                let end = at + close + 4;
                let line_end = memchr(b'\n', &source[end..]).map_or(source.len(), |n| end + n);
                let is_last = source[end..line_end].trim_ascii().is_empty();
                let is_one_line = memchr(b'\n', &source[at..end]).is_none();
                if is_last && is_one_line && !keeps_comments {
                    return Ok((trimmed(at), end));
                }
                at = end;
            }
            quote @ (b'"' | b'\'') => at = quoted_end(source, at, quote),
            _ => at += 1,
        }
    }
    let end = trimmed(lexer.end);
    Ok((end, end))
}

fn quoted_end(source: &[u8], start: usize, quote: u8) -> usize {
    let mut at = start + 1;
    while at < source.len() && source[at] != b'\n' {
        match source[at] {
            b'\\' => at += 2,
            byte if byte == quote => return at + 1,
            _ => at += 1,
        }
    }
    if quote == b'"' {
        at.min(source.len())
    } else {
        start + 1
    }
}

/// Finds the line that ends the branch starting at `from`.
fn branch_end(source: &[u8], from: usize) -> usize {
    let mut depth = 0;
    let mut at = from;
    while let Some(offset) = memchr(b'\n', &source[at..]) {
        let line = at + offset + 1;
        let start = line + spaces(&source[line..]);
        if source.get(start) == Some(&b'#') {
            match name(source, start) {
                b"if" | b"ifdef" | b"ifndef" => depth += 1,
                b"endif" if depth > 0 => depth -= 1,
                b"endif" | b"else" | b"elif" | b"elifdef" | b"elifndef" if depth == 0 => {
                    return line;
                }
                _ => {}
            }
        }
        at = comments_end(source, line);
    }
    source.len()
}

/// Returns the end of a block comment that the line leaves open, or the line's own start.
fn comments_end(source: &[u8], line: usize) -> usize {
    let end = memchr(b'\n', &source[line..]).map_or(source.len(), |n| line + n);
    let mut at = line;
    while let Some(open) = memmem::find(&source[at..end], b"/*") {
        let is_hidden = memmem::find(&source[at..at + open], b"//").is_some();
        let close = memmem::find(&source[at + open + 2..], b"*/");
        let (false, Some(close)) = (is_hidden, close) else {
            return line;
        };
        at += open + close + 4;
        if at > end {
            return at;
        }
    }
    line
}

fn skip_lines(lexer: &mut Lexer, tokens: &mut Vec<Token>, resume: usize, kind: Kind) {
    let text = &lexer.source[lexer.at..resume];
    let Some(first) = text.iter().position(|byte| !byte.is_ascii_whitespace()) else {
        return;
    };
    let before = &text[..first];
    let is_line = |byte: &&u8| **byte == b'\n';
    let start = before
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |at| at + 1);
    let newlines = before.iter().filter(is_line).take(2).count();
    let end = text.trim_ascii_end().len();
    push(
        tokens,
        kind,
        lexer.at + start,
        lexer.at + end,
        newlines as u8,
    );
    lexer.at += end;
}

/// Reads the lines after a `clang-format off` comment as one token.
pub(super) fn switched_off(
    lexer: &mut Lexer,
    tokens: &mut Vec<Token>,
) -> Result<(), Unformattable> {
    let start = lexer.at;
    let comment = tokens.last().map(|token| token.text(lexer.source));
    if !comment.is_some_and(|comment| is_switch(comment, b"off")) {
        return Ok(());
    }
    let resume = switch_on(lexer.source, start);
    let text = &lexer.source[start..resume];
    let line = memchr(b'\n', text).map_or(text, |end| &text[..end]);
    if !line.trim_ascii().is_empty() {
        return Err(problem(
            start,
            "code follows a format-off marker on its line",
        ));
    }
    let resume = balanced_end(lexer, start, resume)
        .ok_or_else(|| problem(start, "switched-off code does not close its brackets"))?;
    skip_lines(lexer, tokens, resume, Kind::Verbatim);
    Ok(())
}

fn is_switch(comment: &[u8], state: &[u8]) -> bool {
    let text = match comment {
        [b'/', b'/', text @ ..] | [b'/', b'*', text @ .., b'*', b'/'] => text.trim_ascii(),
        _ => return false,
    };
    let rest = text
        .strip_prefix(b"clang-format ")
        .and_then(|text| text.strip_prefix(state));
    rest.is_some_and(|rest| rest.is_empty() || rest[0] == b':')
}

fn switch_on(source: &[u8], from: usize) -> usize {
    for found in memmem::find_iter(&source[from..], b"clang-format on") {
        let at = from + found;
        let start = source[..at]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |n| n + 1);
        let end = memchr(b'\n', &source[at..]).map_or(source.len(), |n| at + n);
        if start >= from && is_switch(source[start..end].trim_ascii(), b"on") {
            return start;
        }
    }
    source.len()
}

/// Returns the first line start from `least` on where every bracket opened since `start` is closed.
fn balanced_end(lexer: &Lexer, start: usize, least: usize) -> Option<usize> {
    let mut inner = Lexer {
        at: start,
        honours_switches: false,
        ..Lexer::new(lexer.source, lexer.is_cpp)
    };
    let mut tokens = Vec::new();
    let mut open = Vec::new();
    loop {
        let at = inner.at;
        let line = memchr(b'\n', &lexer.source[at..]).map_or(lexer.source.len(), |n| at + n + 1);
        let ends_line = lexer.source[at..line].trim_ascii().is_empty();
        if open.is_empty() && inner.conditions.is_empty() {
            if at >= least {
                return Some(at);
            }
            if ends_line && line >= least {
                return Some(line);
            }
        }
        if !inner.step(&mut tokens).ok()? {
            return None;
        }
        let expected = match tokens.last()?.kind {
            kind @ (Kind::OpenParen | Kind::OpenSquare | Kind::OpenBrace) => {
                open.push(kind);
                continue;
            }
            Kind::CloseParen => Kind::OpenParen,
            Kind::CloseSquare => Kind::OpenSquare,
            Kind::CloseBrace => Kind::OpenBrace,
            _ => continue,
        };
        if open.pop() != Some(expected) {
            return None;
        }
    }
}
