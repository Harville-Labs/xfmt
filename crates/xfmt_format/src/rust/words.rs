use super::token::Kind;

const CHUNK: usize = 8;
const HIGH: u64 = 0x8080_8080_8080_8080;
const ONES: u64 = 0x0101_0101_0101_0101;
const SPREAD: u64 = 0x6471_fde4_1f22_9dd1;
const SLOTS: usize = 128;

#[derive(Clone, Copy)]
struct Entry {
    packed: u64,
    kind: Kind,
}

static KEYWORDS: [Entry; SLOTS] = keywords();

const fn keywords() -> [Entry; SLOTS] {
    let words: [(&[u8], Kind); 39] = [
        (b"as", Kind::As),
        (b"async", Kind::Async),
        (b"await", Kind::Await),
        (b"break", Kind::Break),
        (b"const", Kind::Const),
        (b"continue", Kind::Continue),
        (b"crate", Kind::Crate),
        (b"dyn", Kind::Dyn),
        (b"else", Kind::Else),
        (b"enum", Kind::Enum),
        (b"extern", Kind::Extern),
        (b"false", Kind::Boolean),
        (b"fn", Kind::Fn),
        (b"for", Kind::For),
        (b"if", Kind::If),
        (b"impl", Kind::Impl),
        (b"in", Kind::In),
        (b"let", Kind::Let),
        (b"loop", Kind::Loop),
        (b"match", Kind::Match),
        (b"mod", Kind::Mod),
        (b"move", Kind::Move),
        (b"mut", Kind::Mut),
        (b"pub", Kind::Pub),
        (b"ref", Kind::Ref),
        (b"return", Kind::Return),
        (b"self", Kind::SelfValue),
        (b"Self", Kind::SelfType),
        (b"static", Kind::Static),
        (b"struct", Kind::Struct),
        (b"super", Kind::Super),
        (b"trait", Kind::Trait),
        (b"true", Kind::Boolean),
        (b"type", Kind::Type),
        (b"unsafe", Kind::Unsafe),
        (b"use", Kind::Use),
        (b"where", Kind::Where),
        (b"while", Kind::While),
        (b"_", Kind::Underscore),
    ];
    let mut table = [Entry {
        packed: 0,
        kind: Kind::Name,
    }; SLOTS];
    let mut at = 0;
    while at < words.len() {
        let (word, kind) = words[at];
        let mut packed = 0;
        let mut length = word.len();
        while length > 0 {
            length -= 1;
            packed = packed << 8 | word[length] as u64;
        }
        let slot = slot(packed);
        assert!(table[slot].packed == 0, "two keywords share a slot");
        table[slot] = Entry { packed, kind };
        at += 1;
    }
    table
}

const fn slot(packed: u64) -> usize {
    (packed.wrapping_mul(SPREAD) >> 57) as usize
}

/// Returns the end of the word at `start`, and which word it is.
#[inline(always)]
pub(super) fn word(source: &[u8], start: usize) -> (usize, Kind) {
    let Some(chunk) = source.get(start..).and_then(<[u8]>::first_chunk::<CHUNK>) else {
        let end = start
            + source[start..]
                .iter()
                .take_while(|&&byte| is_word(byte))
                .count();
        return (end, keyword(&source[start..end]));
    };
    let bytes = u64::from_le_bytes(*chunk);
    let others = !word_bytes(bytes) & HIGH;
    if others != 0 {
        let length = others.trailing_zeros() as usize / 8;
        return (start + length, lookup(bytes & ((1 << (length * 8)) - 1)));
    }
    let mut at = start + CHUNK;
    if source.get(at).is_none_or(|&byte| !is_word(byte)) {
        return (at, lookup(bytes));
    }
    while let Some(chunk) = source.get(at..).and_then(<[u8]>::first_chunk::<CHUNK>) {
        let others = !word_bytes(u64::from_le_bytes(*chunk)) & HIGH;
        if others != 0 {
            return (at + others.trailing_zeros() as usize / 8, Kind::Name);
        }
        at += CHUNK;
    }
    let rest = source[at..]
        .iter()
        .take_while(|&&byte| is_word(byte))
        .count();
    (at + rest, Kind::Name)
}

pub(super) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

fn keyword(word: &[u8]) -> Kind {
    if word.len() > CHUNK {
        return Kind::Name;
    }
    let pack = |packed: u64, &byte: &u8| packed << 8 | u64::from(byte);
    lookup(word.iter().rev().fold(0, pack))
}

#[inline]
fn lookup(packed: u64) -> Kind {
    let entry = &KEYWORDS[slot(packed)];
    if entry.packed == packed {
        entry.kind
    } else {
        Kind::Name
    }
}

#[inline]
fn word_bytes(bytes: u64) -> u64 {
    let from = |low: u8| ONES * u64::from(0x80 - low);
    let ascii = bytes & !HIGH;
    let lower = ascii | (ONES * 0x20);
    let letters = (lower + from(b'a')) & !(lower + from(b'z' + 1));
    let digits = (ascii + from(b'0')) & !(ascii + from(b'9' + 1));
    let underscores = !((ascii ^ (ONES * 0x5F)) + ONES * 0x7F);
    (bytes | letters | digits | underscores) & HIGH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_end_where_they_should_at_every_length() {
        for length in 1..30 {
            for tail in ["", " ", "(            "] {
                let text = format!("{}{tail}", "a".repeat(length));
                assert_eq!(word(text.as_bytes(), 0), (length, Kind::Name));
            }
        }
        for byte in 0..=255_u8 {
            let text = [byte, b' ', b' ', b' ', b' ', b' ', b' ', b' '];
            assert_eq!(word(&text, 0).0, usize::from(is_word(byte)), "byte {byte}");
        }
    }

    #[test]
    fn keywords_are_found_with_and_without_text_after_them() {
        for text in ["continue", "continue 'a;    ", "continue;"] {
            assert_eq!(word(text.as_bytes(), 0), (8, Kind::Continue));
        }
        assert_eq!(word(b"continued     ", 0).1, Kind::Name);
        assert_eq!(word(b"in", 0).1, Kind::In);
        assert_eq!(word(b"int(x)     ", 0).1, Kind::Name);
    }
}
