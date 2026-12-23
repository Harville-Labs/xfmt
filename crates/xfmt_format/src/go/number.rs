use super::token::Kind;

/// Reads the number that `source` starts with, and returns its kind and length.
pub(super) fn read(source: &[u8]) -> Option<(Kind, usize)> {
    let byte = |at: usize| source.get(at).copied().unwrap_or(0);
    let lower = |at: usize| byte(at).to_ascii_lowercase();
    let mut kind = Kind::Integer;
    let base = match (byte(0), lower(1)) {
        (b'0', b'x') => 16,
        (b'0', b'o') => 8,
        (b'0', b'b') => 2,
        _ => 10,
    };
    let prefix = if base == 10 { 0 } else { 2 };
    let mut at = prefix + digits(&source[prefix..], base);
    let mut count = at - prefix;
    if byte(at) == b'.' {
        if base == 8 || base == 2 {
            return None;
        }
        kind = Kind::Float;
        let fraction = digits(&source[at + 1..], base);
        count += fraction;
        at += 1 + fraction;
    }
    if count == 0 {
        return None;
    }
    let exponent = lower(at);
    if exponent == b'e' && base == 10 || exponent == b'p' && base == 16 {
        kind = Kind::Float;
        at += 1 + usize::from(matches!(byte(at + 1), b'+' | b'-'));
        let power = digits(&source[at..], 10);
        if power == 0 {
            return None;
        }
        at += power;
    } else if base == 16 && kind == Kind::Float || matches!(exponent, b'e' | b'p') {
        return None;
    }
    if byte(at) == b'i' {
        return Some((Kind::Imaginary, at + 1));
    }
    let digits = &source[prefix..at];
    let is_invalid = kind == Kind::Integer
        && match base {
            10 => {
                at > 1
                    && digits[0] == b'0'
                    && digits.iter().any(|digit| matches!(digit, b'8' | b'9'))
            }
            8 => digits.iter().any(|digit| matches!(digit, b'8' | b'9')),
            2 => digits.iter().any(|digit| matches!(digit, b'2'..=b'9')),
            _ => false,
        };
    (!is_invalid && !has_loose_underscore(&source[..at])).then_some((kind, at))
}

fn digits(source: &[u8], base: u8) -> usize {
    let is_digit = |byte: &u8| {
        *byte == b'_' || byte.is_ascii_digit() || base == 16 && byte.is_ascii_hexdigit()
    };
    source.iter().take_while(|byte| is_digit(byte)).count()
}

/// Whether an underscore stands anywhere but between two digits.
fn has_loose_underscore(number: &[u8]) -> bool {
    number.windows(2).any(|pair| {
        pair[0] == b'_' && !pair[1].is_ascii_hexdigit()
            || pair[1] == b'_' && !pair[0].is_ascii_alphanumeric()
    }) || number.last() == Some(&b'_')
}
