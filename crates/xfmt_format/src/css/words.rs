use memchr::memmem;

use super::lex::{is_space, name_end, starts_name};

const UNITS: &[&str] = &[
    "px", "em", "rem", "vh", "vw", "s", "ms", "deg", "fr", "ch", "ex", "lh", "rlh", "rex", "cap",
    "rcap", "rch", "ic", "ric", "svw", "lvw", "dvw", "svh", "lvh", "dvh", "vi", "svi", "lvi",
    "dvi", "vb", "svb", "lvb", "dvb", "vmin", "svmin", "lvmin", "dvmin", "vmax", "svmax", "lvmax",
    "dvmax", "cm", "mm", "Q", "in", "pt", "pc", "grad", "rad", "turn", "Hz", "kHz", "dpi", "dpcm",
    "dppx", "x", "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
];

/// Returns where the digits of a number end, and where its unit does.
fn number_parts(source: &[u8], start: usize) -> (usize, usize) {
    let byte = |at: usize| source.get(at).copied().unwrap_or(0);
    let digits = |mut at: usize| {
        while byte(at).is_ascii_digit() {
            at += 1;
        }
        at
    };
    let mut at = digits(start + usize::from(matches!(byte(start), b'+' | b'-')));
    if byte(at) == b'.' && byte(at + 1).is_ascii_digit() {
        at = digits(at + 1);
    }
    if matches!(byte(at), b'e' | b'E') {
        let power = at + 1 + usize::from(matches!(byte(at + 1), b'+' | b'-'));
        if byte(power).is_ascii_digit() {
            at = digits(power);
        }
    }
    let next = byte(at);
    let has_name =
        starts_name(next) || (next == b'-' && (starts_name(byte(at + 1)) || byte(at + 1) == b'-'));
    let unit = if next == b'%' {
        at + 1
    } else if has_name {
        name_end(source, at)
    } else {
        at
    };
    (at, unit)
}

pub(super) fn number_end(source: &[u8], start: usize) -> usize {
    number_parts(source, start).1
}

/// Whether a number has no unit, or one that CSS defines.
pub(super) fn has_known_unit(text: &[u8]) -> bool {
    let (_, unit) = split_number(text);
    let mut units = UNITS.iter().map(|known| known.as_bytes());
    unit.is_empty() || unit == b"%" || units.any(|known| known.eq_ignore_ascii_case(unit))
}

/// Splits a number from its unit.
pub(super) fn split_number(text: &[u8]) -> (&[u8], &[u8]) {
    text.split_at(number_parts(text, 0).0)
}

/// Writes a number in its one form: `0.5` for `.50`, and `1e3` for `1E+3`.
pub(super) fn write_number(text: &[u8], out: &mut Vec<u8>) {
    let (number, unit) = split_number(text);
    let is_power = |byte: &u8| matches!(byte, b'e' | b'E');
    let power_start = number.iter().position(is_power).unwrap_or(number.len());
    let (base, power) = number.split_at(power_start);
    let sign_end = usize::from(matches!(base.first(), Some(b'+' | b'-')));
    let (sign, base) = base.split_at(sign_end);
    out.extend_from_slice(sign);
    if base.starts_with(b".") {
        out.push(b'0');
    }
    let base = match base.iter().position(|&byte| byte == b'.') {
        Some(_) => {
            let kept = base.iter().rposition(|&byte| byte != b'0').unwrap_or(0);
            let kept = kept + usize::from(base[kept] != b'.');
            &base[..kept]
        }
        None => base,
    };
    out.extend_from_slice(base);
    write_power(power, out);
    let known = UNITS
        .iter()
        .find(|known| known.as_bytes().eq_ignore_ascii_case(unit));
    out.extend_from_slice(known.map_or(unit, |known| known.as_bytes()));
}

fn write_power(power: &[u8], out: &mut Vec<u8>) {
    let Some((_, power)) = power.split_first() else {
        return;
    };
    let is_negative = power.starts_with(b"-");
    let digits = &power[usize::from(matches!(power[0], b'+' | b'-'))..];
    let zeros = digits.iter().take_while(|&&byte| byte == b'0').count();
    if zeros == digits.len() {
        return;
    }
    out.push(b'e');
    if is_negative {
        out.push(b'-');
    }
    out.extend_from_slice(&digits[zeros..]);
}

/// Writes a string in double quotes, unless it holds one.
pub(super) fn write_string(text: &[u8], out: &mut Vec<u8>) {
    let inside = &text[1..text.len() - 1];
    let has_quote = inside.contains(&b'"') || memmem::find(inside, b"\\'").is_some();
    if text[0] == b'"' || has_quote {
        out.extend_from_slice(text);
        return;
    }
    out.push(b'"');
    out.extend_from_slice(inside);
    out.push(b'"');
}

pub(super) fn write_lowercase(text: &[u8], out: &mut Vec<u8>) {
    out.extend(text.iter().map(u8::to_ascii_lowercase));
}

/// Whether a `#` word is a color. Its case has no meaning then.
pub(super) fn is_color(text: &[u8]) -> bool {
    matches!(text.len(), 4 | 5 | 7 | 9) && text[1..].iter().all(u8::is_ascii_hexdigit)
}

/// Whether a word is one that every property takes, in any case.
pub(super) fn is_shared_keyword(text: &[u8]) -> bool {
    [&b"initial"[..], b"inherit", b"unset", b"revert"]
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(text))
}

/// Writes `url( a )` without the spaces inside the brackets.
pub(super) fn write_url(text: &[u8], out: &mut Vec<u8>) {
    let inside = &text[4..text.len() - 1];
    let start = inside.iter().position(|&byte| !is_space(byte));
    let end = inside.iter().rposition(|&byte| !is_space(byte));
    out.extend_from_slice(&text[..4]);
    if let (Some(start), Some(end)) = (start, end) {
        let is_escape = inside[end] == b'\\';
        let end = (end + 1 + usize::from(is_escape)).min(inside.len());
        out.extend_from_slice(&inside[start..end]);
    }
    out.push(b')');
}
