use super::{
    MAX_DEPTH,
    atom::{Atoms, Gap, Role},
    lex::{is_space, name_end, string_end},
    value::Verbatim,
    words,
};

/// What the brackets around a part of a selector hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bracket {
    Selectors,
    /// `2n + 1`
    Steps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Last {
    Start,
    Compound,
    Combinator,
    Comma,
}

/// Reads selectors. Its buffer is reused.
#[derive(Default)]
pub(super) struct Selectors {
    brackets: Vec<Bracket>,
}

impl Selectors {
    /// Reads one selector into atoms and returns where the comma after it is, or the end.
    pub(super) fn read(
        &mut self,
        source: &[u8],
        start: usize,
        end: usize,
        atoms: &mut Atoms,
    ) -> Result<usize, Verbatim> {
        self.brackets.clear();
        let source = &source[..end];
        let mut last = Last::Start;
        let mut is_spaced = false;
        let mut at = start;
        while let Some(&byte) = source.get(at) {
            if is_space(byte) {
                is_spaced = true;
                at += 1;
                continue;
            }
            let gap = match last {
                Last::Start => Gap::None,
                Last::Combinator => Gap::Space,
                Last::Comma => Gap::Line,
                Last::Compound if is_spaced => Gap::Line,
                Last::Compound => Gap::None,
            };
            let from = at;
            is_spaced = false;
            match byte {
                b',' if self.brackets.is_empty() => {
                    mark_several_parts(&source[start..at], atoms);
                    return Ok(at);
                }
                b',' => {
                    at += 1;
                    atoms.push(Role::Comma, Gap::None, from, at, source);
                    last = Last::Comma;
                }
                b'>' | b'+' | b'~' => {
                    at += 1;
                    while byte == b'>' && source.get(at) == Some(&b'>') {
                        at += 1;
                    }
                    let gap = if last == Last::Compound {
                        Gap::Line
                    } else {
                        gap
                    };
                    let has_steps = self.brackets.last() == Some(&Bracket::Steps);
                    let gap = if has_steps && gap == Gap::Line {
                        Gap::Space
                    } else {
                        gap
                    };
                    atoms.push(Role::Text, gap, from, at, source);
                    last = Last::Combinator;
                }
                b'(' => {
                    if self.brackets.len() == MAX_DEPTH {
                        return Err(Verbatim);
                    }
                    self.brackets.push(bracket(&source[start..at]));
                    at += 1;
                    atoms.push(Role::Open, gap, from, at, source);
                    last = Last::Start;
                }
                b')' => {
                    self.brackets.pop().ok_or(Verbatim)?;
                    at += 1;
                    atoms.push(Role::Close, Gap::None, from, at, source);
                    last = Last::Compound;
                }
                b'[' => {
                    at = push_attribute(source, from, gap, atoms).ok_or(Verbatim)?;
                    last = Last::Compound;
                }
                b'"' | b'\'' => {
                    at = string_end(source, at).ok_or(Verbatim)?;
                    let text = &source[from..at];
                    atoms.push_new(Role::Text, gap, |out| words::write_string(text, out));
                    last = Last::Compound;
                }
                _ => {
                    at = compound_end(source, at);
                    if at == from {
                        return Err(Verbatim);
                    }
                    push_compound(source, from, at, gap, self.brackets.last().copied(), atoms);
                    last = Last::Compound;
                }
            }
        }
        mark_several_parts(&source[start..], atoms);
        if self.brackets.is_empty() && matches!(last, Last::Compound | Last::Combinator) {
            Ok(end)
        } else {
            Err(Verbatim)
        }
    }
}

/// A selector with more than two parts has its brackets one step further in.
fn mark_several_parts(selector: &[u8], atoms: &mut Atoms) {
    let (mut depth, mut parts, mut last) = (0usize, 0, b' ');
    for &byte in selector {
        match byte {
            _ if last == b'\\' => {}
            b'(' | b'[' => {
                parts += usize::from(byte == b'[' && depth == 0);
                depth += 1;
            }
            b')' | b']' => depth = depth.saturating_sub(1),
            b'.' | b'#' if depth == 0 => parts += 1,
            b':' if depth == 0 && last != b':' => parts += 1,
            _ if depth == 0 && is_space(last) && !is_space(byte) => parts += 1,
            _ => {}
        }
        last = byte;
    }
    if let Some(first) = atoms.list.first_mut() {
        first.starts_words = parts > 2;
    }
}

fn bracket(before: &[u8]) -> Bracket {
    let name = before.iter().rposition(|&byte| byte == b':');
    let name = name.map_or(&b""[..], |colon| &before[colon + 1..]);
    if name
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case(b"nth-"))
    {
        Bracket::Steps
    } else {
        Bracket::Selectors
    }
}

/// Returns where a run of names, dots, colons and the like ends.
fn compound_end(source: &[u8], mut at: usize) -> usize {
    while let Some(&byte) = source.get(at) {
        at = match byte {
            b'.' | b'#' | b'*' | b'&' | b'|' | b':' | b'%' | b'@' => at + 1,
            _ => {
                let end = name_end(source, at);
                if end == at {
                    return at;
                }
                end
            }
        };
    }
    at
}

fn push_compound(
    source: &[u8],
    start: usize,
    end: usize,
    gap: Gap,
    bracket: Option<Bracket>,
    atoms: &mut Atoms,
) {
    let text = &source[start..end];
    let has_steps = bracket == Some(Bracket::Steps) && !text.starts_with(b".");
    let has_pseudo = text.contains(&b':');
    if !(has_steps || has_pseudo) || !text.iter().any(u8::is_ascii_uppercase) {
        atoms.push(Role::Text, gap, start, end, source);
        return;
    }
    atoms.push_new(Role::Text, gap, |out| {
        if !has_pseudo {
            words::write_lowercase(text, out);
            return;
        }
        let mut at = 0;
        while at < text.len() {
            let next = if text[at] == b':' {
                at + 1
            } else {
                name_end(text, at).max(at + 1)
            };
            let part = &text[at..next];
            if at > 0 && text[at - 1] == b':' && !part.starts_with(b"--") {
                words::write_lowercase(part, out);
            } else {
                out.extend_from_slice(part);
            }
            at = next;
        }
    });
}

/// Reads `[name="value" i]` and returns where it ends.
fn push_attribute(source: &[u8], open: usize, gap: Gap, atoms: &mut Atoms) -> Option<usize> {
    let skip_space = |mut at: usize| {
        while source.get(at).copied().is_some_and(is_space) {
            at += 1;
        }
        at
    };
    let name = skip_space(open + 1);
    let mut name_stop = name;
    while let Some(&byte) = source.get(name_stop) {
        let is_namespace = matches!(byte, b'|' | b'*') && source.get(name_stop + 1) != Some(&b'=');
        let end = if is_namespace {
            name_stop + 1
        } else {
            name_end(source, name_stop)
        };
        if end == name_stop {
            break;
        }
        name_stop = end;
    }
    if name_stop == name {
        return None;
    }
    let operator = skip_space(name_stop);
    let mut at = operator;
    let (mut value, mut flag) = (0..0, 0..0);
    if *source.get(at)? != b']' {
        at += usize::from(matches!(source[at], b'~' | b'|' | b'^' | b'$' | b'*'));
        if *source.get(at)? != b'=' {
            return None;
        }
        at += 1;
        let start = skip_space(at);
        let end = match *source.get(start)? {
            b'"' | b'\'' => string_end(source, start)?,
            _ => {
                let is_end = |byte: &u8| is_space(*byte) || *byte == b']' || *byte == b'/';
                start + source[start..].iter().position(is_end)?
            }
        };
        value = start..end;
        let after = skip_space(end);
        let flag_end = name_end(source, after);
        flag = after..flag_end;
        name_stop = name_stop.min(operator);
        let operator_text = &source[operator..at];
        let close = skip_space(flag_end);
        if *source.get(close)? != b']' || value.is_empty() {
            return None;
        }
        atoms.push_new(Role::Text, gap, |out| {
            out.push(b'[');
            out.extend_from_slice(source[name..name_stop].trim_ascii_end());
            out.extend_from_slice(operator_text);
            write_attribute_value(&source[value.clone()], out);
            if !flag.is_empty() {
                out.push(b' ');
                out.extend_from_slice(source[flag.clone()].trim_ascii_end());
            }
            out.push(b']');
        });
        return Some(close + 1);
    }
    let _ = (value, flag);
    atoms.push_new(Role::Text, gap, |out| {
        out.push(b'[');
        out.extend_from_slice(source[name..name_stop].trim_ascii_end());
        out.push(b']');
    });
    Some(at + 1)
}

/// Whether a value can stand without quotes. Browsers skip a rule with any other, and quotes
/// would turn it on.
fn is_plain_name(text: &[u8]) -> bool {
    let start = text.iter().position(|&byte| byte != b'-');
    start.is_some_and(|start| start < 2 && !text[start].is_ascii_digit())
        && text
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | 0x80..))
}

fn write_attribute_value(text: &[u8], out: &mut Vec<u8>) {
    if matches!(text[0], b'"' | b'\'') {
        words::write_string(text, out);
    } else if !is_plain_name(text) {
        out.extend_from_slice(text);
    } else {
        out.push(b'"');
        out.extend_from_slice(text);
        out.push(b'"');
    }
}
