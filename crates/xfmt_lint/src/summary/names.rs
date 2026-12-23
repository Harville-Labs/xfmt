use memchr::{memchr, memchr2};

use crate::{
    code::Code,
    interner::stable_hash,
    token::{Token, Tokens},
};

/// Words that look like variables but always mean the same type.
const TYPES: &[&str] = &[
    "bool",
    "boolean",
    "byte",
    "bytes",
    "char",
    "complex128",
    "complex64",
    "double",
    "f32",
    "f64",
    "float",
    "float32",
    "float64",
    "i128",
    "i16",
    "i32",
    "i64",
    "i8",
    "int",
    "int16",
    "int32",
    "int64",
    "int8",
    "isize",
    "long",
    "rune",
    "short",
    "size_t",
    "str",
    "string",
    "u128",
    "u16",
    "u32",
    "u64",
    "u8",
    "uint",
    "uint16",
    "uint32",
    "uint64",
    "uint8",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "unsigned",
    "signed",
    "usize",
    "void",
];

/// Whether a string is a statement of its own, which says something to a reader and uses nothing.
fn is_docstring(tokens: &[Token], index: usize) -> bool {
    let continues = |before: usize| {
        let code = tokens[before].code();
        code.is_any(b"([{,=+") || code.is_string()
    };
    tokens[index].starts_line()
        && tokens.get(index + 1).is_none_or(Token::starts_line)
        && !index.checked_sub(1).is_some_and(continues)
}

/// The endings of files that others can import.
pub const SCRIPTS: &[&str] = &[
    ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".svelte", ".vue",
];

/// What one word of a file is, wherever it stands.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Name {
    pub(super) hash: u64,
    pub(super) count: u32,
    /// The first and the last token that has the word.
    first: u32,
    last: u32,
    /// Whether it is `self` or what another language calls that.
    pub(super) is_self: bool,
    /// Whether a copy of the code may use another word here.
    pub(super) can_change: bool,
}

/// The words of a file by their codes.
#[derive(Default)]
pub(super) struct Names {
    list: Vec<Name>,
    /// The files that strings could mean.
    pub(super) files: Vec<u32>,
}

impl Names {
    pub(super) fn read(&mut self, source: &[u8], tokens: &mut Tokens, is_python: bool) {
        self.list.clear();
        self.files.clear();
        self.list
            .resize(tokens.interner.code_count(), Name::default());
        let Tokens { list, interner, .. } = tokens;
        for (at, (index, token)) in (0..).zip(list.iter()).enumerate() {
            let code = token.code();
            if code.is_word() {
                self.add(code, token.text(source), index);
            } else if code.is_string() && !(is_python && is_docstring(list, at)) {
                for word in names_in(token.text(source)) {
                    self.add(interner.intern(word), word, index);
                }
                if memchr2(b'/', b'.', token.text(source)).is_some() {
                    let stems = file_stems(token.text(source));
                    self.files.extend(stems.map(name_hash));
                }
            }
        }
    }

    pub(super) fn of(&self, code: Code) -> Name {
        self.list.get(code.0 as usize).copied().unwrap_or_default()
    }

    pub(super) fn mentions(&self) -> impl Iterator<Item = u32> {
        self.list
            .iter()
            .filter(|name| name.count > 0)
            .map(|name| short(name.hash))
    }

    /// Whether a word only appears between two tokens.
    pub(super) fn are_all_within(&self, code: Code, start: usize, end: usize) -> bool {
        let name = self.of(code);
        name.first as usize >= start && (name.last as usize) < end
    }

    #[inline]
    fn add(&mut self, code: Code, text: &[u8], token: u32) {
        let index = code.0 as usize;
        if index >= self.list.len() {
            self.list.resize(index + 1, Name::default());
        }
        let name = &mut self.list[index];
        if name.count == 0 {
            name.first = token;
            name.hash = stable_hash(text);
            name.is_self = matches!(text, b"self" | b"this" | b"cls");
            name.can_change = !name.is_self && may_be_variable(text);
        }
        name.count += 1;
        name.last = token;
    }
}

/// The words in a text that isn't code.
pub(super) fn names_in(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|&byte| !is_part_of_name(byte))
        .filter(|word| word.len() > 1 && !word[0].is_ascii_digit())
}

/// The names, without folders and extensions, of what could be files in a text.
pub(super) fn file_stems(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|&byte| byte <= b' ' || b"\"'`(),;=<>?".contains(&byte))
        .filter(|part| {
            memchr(b'/', part).is_some()
                || SCRIPTS
                    .iter()
                    .any(|ending| part.ends_with(ending.as_bytes()))
        })
        .filter_map(|part| part.rsplit(|&byte| byte == b'/').next())
        .filter_map(|name| name.split(|&byte| byte == b'.').next())
        .filter(|stem| stem.len() > 1)
}

/// How a summary writes a name.
pub fn name_hash(name: &[u8]) -> u32 {
    short(stable_hash(name))
}

/// Whether a byte can be inside a name.
pub fn is_part_of_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || byte >= 0x80
}

pub(super) fn short(hash: u64) -> u32 {
    let bytes = hash.to_le_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn may_be_variable(word: &[u8]) -> bool {
    !word[0].is_ascii_uppercase()
        && word != b"super"
        && !TYPES.iter().any(|name| name.as_bytes() == word)
}
