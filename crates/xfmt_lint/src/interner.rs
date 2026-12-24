use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasher, Hasher, RandomState},
    sync::LazyLock,
};

use crate::code::{Code, FIRST_WORD, WORDS};

const INITIAL_SLOTS: usize = 4096;
const STABLE_SEED: u64 = 0x2D35_8DCC_AA6C_78A5;

#[derive(Clone, Copy)]
struct Slot {
    hash: u64,
    code: Code,
}

const EMPTY: Slot = Slot {
    hash: 0,
    code: Code::NONE,
};

pub(crate) struct Interner {
    slots: Vec<Slot>,
    added: Vec<usize>,
    first_added: u32,
    seed: u64,
    /// The listed words that were asked for, by their places in the list.
    seen: Vec<bool>,
}

impl Default for Interner {
    fn default() -> Self {
        let mut interner = Self {
            slots: vec![EMPTY; INITIAL_SLOTS],
            added: Vec::new(),
            first_added: WORDS.last().map_or(0, |(code, _)| code.0 + 1),
            seed: RandomState::new().hash_one(0u8),
            seen: vec![false; WORDS.len()],
        };
        for (code, text) in WORDS {
            let hash = interner.hash(text.as_bytes());
            let slot = interner.find(hash);
            interner.slots[slot] = Slot { hash, code: *code };
        }
        interner
    }
}

impl Interner {
    pub(crate) fn forget_added(&mut self) {
        for slot in self.added.drain(..) {
            self.slots[slot] = EMPTY;
        }
        self.seen.fill(false);
    }

    /// Whether any of some listed words was asked for since the last `forget_added`.
    pub(crate) fn has_seen(&self, is_wanted: impl Fn(Code) -> bool) -> bool {
        let mut words = WORDS.iter().zip(&self.seen);
        words.any(|(&(code, _), &is_seen)| is_seen && is_wanted(code))
    }

    /// Whether a word was asked for since the last `forget_added`.
    pub(crate) fn knows(&self, word: &[u8]) -> bool {
        let code = self.slots[self.find(self.hash(word))].code;
        code != Code::NONE && (!code.is_listed() || self.seen[(code.0 - FIRST_WORD) as usize])
    }

    pub(crate) fn code_count(&self) -> usize {
        self.first_added as usize + self.added.len()
    }

    #[inline]
    pub(crate) fn intern(&mut self, word: &[u8]) -> Code {
        let hash = self.hash(word);
        let slot = self.find(hash);
        let found = self.slots[slot];
        if found.code != Code::NONE {
            if found.code.is_listed() {
                self.seen[(found.code.0 - FIRST_WORD) as usize] = true;
            }
            return found.code;
        }
        self.add(hash, slot)
    }

    fn add(&mut self, hash: u64, slot: usize) -> Code {
        let position = u32::try_from(self.added.len()).unwrap_or(u32::MAX / 4);
        let code = Code(self.first_added + position);
        self.slots[slot] = Slot { hash, code };
        self.added.push(slot);
        if self.code_count() * 2 > self.slots.len() {
            self.grow();
        }
        code
    }

    fn grow(&mut self) {
        let larger = vec![EMPTY; self.slots.len() * 4];
        let old = std::mem::replace(&mut self.slots, larger);
        self.added.clear();
        let first_added = self.first_added;
        let entries = || old.iter().filter(|entry| entry.code != Code::NONE);
        for entry in entries().filter(|entry| entry.code.0 < first_added) {
            let slot = self.find(entry.hash);
            self.slots[slot] = *entry;
        }
        for entry in entries().filter(|entry| entry.code.0 >= first_added) {
            let slot = self.find(entry.hash);
            self.slots[slot] = *entry;
            self.added.push(slot);
        }
    }

    #[inline]
    fn find(&self, hash: u64) -> usize {
        let mask = self.slots.len() - 1;
        let mut slot = usize::try_from(hash >> 32).unwrap_or_default() & mask;
        loop {
            let entry = self.slots[slot];
            if entry.code == Code::NONE || entry.hash == hash {
                return slot;
            }
            slot = (slot + 1) & mask;
        }
    }

    #[inline]
    pub(crate) fn hash(&self, word: &[u8]) -> u64 {
        hash_with(self.seed, word)
    }
}

static SEED: LazyLock<u64> = LazyLock::new(|| RandomState::new().hash_one(0u8));

/// Values by the words of a source.
pub(crate) type WordMap<'a, T> = HashMap<&'a str, T, WordHashes>;
pub(crate) type WordSet<'a> = HashSet<&'a str, WordHashes>;

/// Hashes short texts quickly, and in another way in each run, so that no source can be made to
/// have words with the same hashes.
#[derive(Clone, Copy, Default)]
pub(crate) struct WordHashes;

pub(crate) struct WordHasher(u64);

impl BuildHasher for WordHashes {
    type Hasher = WordHasher;

    fn build_hasher(&self) -> WordHasher {
        WordHasher(*SEED)
    }
}

impl Hasher for WordHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0 = hash_with(self.0, bytes);
    }
}

/// Hashes a word to the same number in every run.
pub(crate) fn stable_hash(word: &[u8]) -> u64 {
    hash_with(STABLE_SEED, word)
}

#[inline]
fn hash_with(seed: u64, word: &[u8]) -> u64 {
    let length = word.len();
    let (head, tail) = match length {
        0 => (0, 0),
        1..4 => {
            let (first, middle, last) = (word[0], word[length / 2], word[length - 1]);
            (
                u64::from(first) << 16 | u64::from(middle) << 8 | u64::from(last),
                0,
            )
        }
        4..8 => (four(word), four(&word[length - 4..])),
        _ => (eight(word), eight(&word[length - 8..])),
    };
    let mut state = seed ^ (length as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    if length > 16 {
        for chunk in word[8..length - 8].chunks(8) {
            let mut padded = [0; 8];
            padded[..chunk.len()].copy_from_slice(chunk);
            state = fold(state ^ u64::from_le_bytes(padded), 0xA076_1D64_78BD_642F);
        }
    }
    fold(
        state ^ head,
        tail ^ seed.rotate_left(32) ^ 0xE703_7ED1_A0B4_28DB,
    )
}

#[inline]
pub(crate) fn fold(left: u64, right: u64) -> u64 {
    let product = u128::from(left).wrapping_mul(u128::from(right));
    let bytes = product.to_le_bytes();
    eight(&bytes) ^ eight(&bytes[8..])
}

#[inline]
fn four(bytes: &[u8]) -> u64 {
    bytes
        .first_chunk()
        .map_or(0, |chunk| u64::from(u32::from_le_bytes(*chunk)))
}

#[inline]
fn eight(bytes: &[u8]) -> u64 {
    bytes
        .first_chunk()
        .map_or(0, |chunk| u64::from_le_bytes(*chunk))
}

#[cfg(test)]
mod tests {
    use super::Interner;
    use crate::code::word;

    #[test]
    fn a_word_keeps_its_code_until_added_words_are_forgotten() {
        let mut interner = Interner::default();
        let names: Vec<String> = (0..20_000).map(|n| format!("name_{n}")).collect();
        let codes: Vec<_> = names
            .iter()
            .map(|n| interner.intern(n.as_bytes()))
            .collect();
        let again: Vec<_> = names
            .iter()
            .map(|n| interner.intern(n.as_bytes()))
            .collect();
        assert_eq!(codes, again);
        assert_eq!(interner.intern(b"import"), word::IMPORT);
        interner.forget_added();
        assert_eq!(interner.intern(b"import"), word::IMPORT);
        assert_eq!(interner.intern(b"other"), codes[0]);
    }
}
