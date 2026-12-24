/// Splits a text at the spaces that aren't in quotes.
pub fn words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    std::iter::from_fn(move || {
        at += text[at..]
            .iter()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
        let start = at;
        let mut quote = None;
        while let Some(&byte) = text.get(at) {
            match (quote, byte) {
                (None, _) if byte.is_ascii_whitespace() => break,
                (None, b'"' | b'\'') => quote = Some(byte),
                (Some(open), _) if open == byte => quote = None,
                (None | Some(b'"'), b'\\') => at += 1,
                _ => {}
            }
            at += 1;
        }
        at = at.min(text.len());
        (start < at).then(|| &text[start..at])
    })
}

/// How quotes work in the text of an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Quoting {
    /// None, as in `COPY a b`.
    Never,
    /// `"` only, as in `CMD ["a"]`.
    Json,
    /// `"` and `'`, as in `ENV a="b c"`, with the byte that escapes one.
    Pairs(u8),
    Shell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Inside {
    Single,
    Double,
    Backtick,
    Parens,
    Braces,
}

/// Tells for each byte whether spaces there only separate words. Returns `None` if a quote or a
/// bracket is never closed, because then the rest was misread.
pub(super) fn separates(text: &[u8], quoting: Quoting) -> Option<Vec<bool>> {
    let mut result = Vec::with_capacity(text.len() + 1);
    let mut around: Vec<Inside> = Vec::new();
    let mut is_escaped = false;
    for (at, &byte) in text.iter().enumerate() {
        let inside = around.last().copied();
        let is_text = matches!(
            inside,
            Some(Inside::Single | Inside::Double | Inside::Braces)
        );
        result.push(!is_text && !is_escaped);
        if std::mem::take(&mut is_escaped) || quoting == Quoting::Never {
            continue;
        }
        let next = text.get(at + 1);
        let is_shell = quoting == Quoting::Shell;
        let escape = match quoting {
            Quoting::Pairs(escape) => escape,
            _ => b'\\',
        };
        let starts_word = at == 0 || matches!(text[at - 1], b' ' | b'\t' | b';' | b'(');
        match (inside, byte) {
            (Some(Inside::Single), b'\'') => {
                around.pop();
            }
            (Some(Inside::Single), _) => {}
            (_, _) if byte == escape => is_escaped = true,
            (Some(Inside::Double), b'"') => {
                around.pop();
            }
            (_, b'"') => around.push(Inside::Double),
            (None | Some(Inside::Parens | Inside::Backtick), b'\'') if quoting != Quoting::Json => {
                around.push(Inside::Single);
            }
            (Some(Inside::Backtick), b'`') if is_shell => {
                around.pop();
            }
            (_, b'`') if is_shell => around.push(Inside::Backtick),
            (_, b'(') if is_shell && (!is_text || text[at.max(1) - 1] == b'$') => {
                around.push(Inside::Parens);
            }
            (Some(Inside::Parens), b')') => {
                around.pop();
            }
            (_, b'{') if is_shell && at > 0 && text[at - 1] == b'$' => around.push(Inside::Braces),
            (Some(Inside::Braces), b'}') => {
                around.pop();
            }
            (None, b'#') if is_shell && starts_word && next.is_some() => {
                result.resize(text.len(), true);
                break;
            }
            _ => {}
        }
    }
    result.push(true);
    around.is_empty().then_some(result)
}
