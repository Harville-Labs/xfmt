use super::{
    line::{Line, List},
    spacing,
    token::{Kind, NONE, Role, Token},
};

/// Works out the spaces, breaks and widths of a line whose tokens have their roles.
pub(super) fn measure(
    source: &[u8],
    tokens: &mut [Token],
    lines: &[Line],
    lists: &[List],
    line: &Line,
    line_width: usize,
) {
    let (first, last) = (line.first as usize, line.last as usize);
    let (mut column, mut forced) = (0, 0);
    let mut at = first;
    let template = template_end(tokens, first, last);
    while at <= last {
        let token = tokens[at];
        let mut space = false;
        let mut must_break = false;
        if at > first {
            let left = tokens[at - 1];
            let follows = tokens[at + 1].newlines > 0;
            must_break = breaks_between(&left, &token, follows) || template == Some(at);
            space = !must_break && spacing::space_before(source, tokens, at, first);
        }
        forced += u32::from(must_break || spans_lines(source, &token));
        let entry = &mut tokens[at];
        (entry.space, entry.must_break) = (space, must_break);
        (entry.offset, entry.forced) = (column + u32::from(space), forced);
        if !source[entry.start as usize..entry.end as usize].is_ascii() {
            entry.width = xfmt_layout::display_width(entry.text(source)) as u32;
        }
        column = entry.offset + entry.width;
        at += 1;
        if token.kind != Kind::OpenBrace || token.mate == NONE || token.mate as usize > last {
            continue;
        }
        let close = token.mate as usize;
        match token.role {
            Role::LambdaBrace => {
                match joined_width(tokens, lines, lists, token.lines, line_width) {
                    Some(0) => {}
                    Some(width) => column += width + 2,
                    None => forced += 1,
                }
                (tokens[close].space, tokens[close].must_break) = (false, false);
                (tokens[close].offset, tokens[close].forced) = (column, forced);
                column += 1;
                at = close + 1;
            }
            Role::ListBrace | Role::EnumBrace if ends_with_comma(tokens, close) => forced += 1,
            _ => {}
        }
    }
}

/// Returns the width of a nested block that can stay on its line, or `None`.
pub(super) fn joined_width(
    tokens: &[Token],
    lines: &[Line],
    lists: &[List],
    list: u32,
    line_width: usize,
) -> Option<u32> {
    let list = lists.get(list as usize)?;
    if list.first == NONE {
        return Some(0);
    }
    if list.first != list.last {
        return None;
    }
    statement_width(tokens, &lines[list.first as usize], line_width)
}

/// Returns the width of a statement that may share a line with the braces around it.
pub(super) fn statement_width(tokens: &[Token], line: &Line, line_width: usize) -> Option<u32> {
    let (first, last) = (&tokens[line.first as usize], &tokens[line.last as usize]);
    let can_join = first.forced == last.forced
        && first.forced == 0
        && !first.is_island()
        && !last.is_comment()
        && !first.is_comment()
        && !matches!(last.kind, Kind::OpenBrace | Kind::Colon)
        && !line.continues;
    let width = last.offset + last.width;
    (can_join && (width as usize) < line_width).then_some(width)
}

fn ends_with_comma(tokens: &[Token], close: usize) -> bool {
    let is_code = |token: &&Token| !token.is_comment() && !token.is_island();
    let last = tokens[..close].iter().rev().find(is_code);
    last.is_some_and(|last| last.kind == Kind::Comma)
}

/// Whether a break must stay between two tokens, where a line feed may follow the second.
fn breaks_between(left: &Token, right: &Token, ends_line: bool) -> bool {
    if left.is_directive() && right.is_comment() {
        return right.newlines > 0;
    }
    if left.is_comment() {
        return left.kind == Kind::LineComment || right.newlines > 0 || right.is_island();
    }
    left.is_island()
        || right.is_island()
        || right.is_comment() && right.newlines > 0 && ends_line
        || left.kind == Kind::String && right.kind == Kind::String
}

fn spans_lines(source: &[u8], token: &Token) -> bool {
    matches!(token.kind, Kind::BlockComment | Kind::String)
        && memchr::memchr(b'\n', token.text(source)).is_some()
}

/// Returns the token after `template <...>` at the start of a line.
fn template_end(tokens: &[Token], first: usize, last: usize) -> Option<usize> {
    if tokens[first].kind != Kind::Template || first == last {
        return None;
    }
    let open = &tokens[first + 1];
    let ends = open.role == Role::TemplateOpen && (open.mate as usize) < last;
    ends.then_some(open.mate as usize + 1)
}
