use super::{
    head::Head,
    lex::{CLASS, DIGIT, WORD},
    token::Kind,
};

const CHUNK: usize = 8;
const HIGH: u64 = 0x8080_8080_8080_8080;
const SPREAD: u64 = 0x8afd_2973_f863_3959;
const SLOTS: usize = 128;

/// A name or keyword, read eight bytes at a time.
#[derive(Debug, Clone, Copy)]
pub(super) struct Word {
    pub(super) end: usize,
    /// The bytes of a word of up to eight bytes, and zero for a longer one.
    packed: u64,
}

#[derive(Clone, Copy)]
struct Entry {
    packed: u64,
    kind: Kind,
    head: Head,
}

static KEYWORDS: [Entry; SLOTS] = keywords();

const fn keywords() -> [Entry; SLOTS] {
    let words: [(&[u8], Kind, Head); 35] = [
        (b"and", Kind::And, Head::Expression),
        (b"or", Kind::Or, Head::Expression),
        (b"not", Kind::Not, Head::Expression),
        (b"in", Kind::In, Head::Expression),
        (b"is", Kind::Is, Head::Expression),
        (b"if", Kind::If, Head::If),
        (b"else", Kind::Else, Head::Else),
        (b"for", Kind::For, Head::For),
        (b"as", Kind::As, Head::Expression),
        (b"from", Kind::From, Head::From),
        (b"import", Kind::Import, Head::Import),
        (b"lambda", Kind::Lambda, Head::Expression),
        (b"yield", Kind::Yield, Head::Expression),
        (b"await", Kind::Await, Head::Expression),
        (b"async", Kind::Async, Head::Async),
        (b"elif", Kind::Keyword, Head::Elif),
        (b"while", Kind::Keyword, Head::While),
        (b"with", Kind::Keyword, Head::With),
        (b"def", Kind::Keyword, Head::Def),
        (b"class", Kind::Keyword, Head::Class),
        (b"return", Kind::Keyword, Head::Return),
        (b"raise", Kind::Keyword, Head::Raise),
        (b"assert", Kind::Keyword, Head::Assert),
        (b"del", Kind::Keyword, Head::Del),
        (b"global", Kind::Keyword, Head::Global),
        (b"nonlocal", Kind::Keyword, Head::Global),
        (b"pass", Kind::Keyword, Head::Word),
        (b"break", Kind::Keyword, Head::Word),
        (b"continue", Kind::Keyword, Head::Word),
        (b"try", Kind::Keyword, Head::Try),
        (b"except", Kind::Keyword, Head::Except),
        (b"finally", Kind::Keyword, Head::Finally),
        (b"match", Kind::Name, Head::Match),
        (b"case", Kind::Name, Head::Case),
        (b"type", Kind::Name, Head::TypeAlias),
    ];
    let mut table = [Entry {
        packed: 0,
        kind: Kind::Name,
        head: Head::Expression,
    }; SLOTS];
    let mut at = 0;
    while at < words.len() {
        let (word, kind, head) = words[at];
        let mut packed = 0;
        let mut length = word.len();
        while length > 0 {
            length -= 1;
            packed = packed << 8 | word[length] as u64;
        }
        let slot = slot(packed);
        assert!(table[slot].packed == 0, "two keywords share a slot");
        table[slot] = Entry { packed, kind, head };
        at += 1;
    }
    table
}

const fn slot(packed: u64) -> usize {
    (packed.wrapping_mul(SPREAD) >> 57) as usize
}

impl Word {
    /// Reads the word at `start`, which must hold at least one letter, digit or underscore.
    #[inline]
    pub(super) fn at(source: &[u8], start: usize) -> Self {
        let mut at = start;
        while let Some(chunk) = source.get(at..).and_then(<[u8]>::first_chunk::<CHUNK>) {
            let bytes = u64::from_le_bytes(*chunk);
            let others = !word_bytes(bytes) & HIGH;
            if others == 0 {
                at += CHUNK;
                continue;
            }
            let length = others.trailing_zeros() as usize / 8;
            let is_first = at == start;
            let kept = bytes & ((1 << (length * 8)) - 1);
            return Self {
                end: at + length,
                packed: if is_first || length == 0 && at - start == CHUNK {
                    if is_first {
                        kept
                    } else {
                        Self::pack(&source[start..at])
                    }
                } else {
                    0
                },
            };
        }
        let is_word = |byte: &u8| matches!(CLASS[usize::from(*byte)], WORD | DIGIT);
        let end = at + source[at..].iter().take_while(|byte| is_word(byte)).count();
        Self {
            end,
            packed: Self::pack(&source[start..end]),
        }
    }

    fn pack(word: &[u8]) -> u64 {
        if word.len() > CHUNK {
            return 0;
        }
        word.iter()
            .rev()
            .fold(0, |packed, &byte| packed << 8 | u64::from(byte))
    }

    pub(super) fn kind(self) -> Kind {
        let entry = &KEYWORDS[slot(self.packed)];
        if entry.packed == self.packed {
            entry.kind
        } else {
            Kind::Name
        }
    }

    pub(super) fn head(self) -> Head {
        let entry = &KEYWORDS[slot(self.packed)];
        if entry.packed == self.packed {
            entry.head
        } else {
            Head::Expression
        }
    }
}

/// Sets the high bit of every byte that is an ASCII letter, digit or underscore, or not ASCII.
fn word_bytes(bytes: u64) -> u64 {
    const ONES: u64 = 0x0101_0101_0101_0101;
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
    fn word_bytes_agree_with_the_byte_table() {
        for byte in 0..=255_u8 {
            for lane in 0..CHUNK {
                let bytes = u64::from(byte) << (lane * 8) | u64::from(b' ') << ((lane + 1) % 8 * 8);
                let marked = word_bytes(bytes) >> (lane * 8 + 7) & 1 == 1;
                let expected = matches!(CLASS[usize::from(byte)], WORD | DIGIT);
                assert_eq!(marked, expected, "byte {byte} in lane {lane}");
            }
        }
    }

    #[test]
    fn words_end_where_they_should_at_every_length() {
        for length in 1..30 {
            for tail in ["", " ", "(            "] {
                let text = format!("{}{tail}", "a".repeat(length));
                assert_eq!(Word::at(text.as_bytes(), 0).end, length);
            }
        }
    }

    #[test]
    fn keywords_are_found_with_and_without_text_after_them() {
        for text in ["nonlocal", "nonlocal x, y, z"] {
            assert_eq!(Word::at(text.as_bytes(), 0).head(), Head::Global);
        }
        assert_eq!(Word::at(b"nonlocals = 1     ", 0).head(), Head::Expression);
        assert_eq!(Word::at(b"in", 0).kind(), Kind::In);
        assert_eq!(Word::at(b"int(x)     ", 0).kind(), Kind::Name);
    }
}
