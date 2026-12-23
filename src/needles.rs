use std::sync::atomic::{AtomicBool, Ordering};

use xfmt_lint::name_hash;

/// Texts to look for in many files, by their hashes.
pub(crate) struct Needles<'a> {
    texts: &'a [String],
    /// For each byte, the lengths of the texts that start with it, as bits.
    lengths: [u64; 256],
    hashes: Vec<u32>,
    found: Vec<AtomicBool>,
}

impl<'a> Needles<'a> {
    pub(crate) fn new(texts: &'a [String]) -> Self {
        let hashes = texts.iter().map(|text| name_hash(text.as_bytes()));
        let mut hashes: Vec<_> = hashes.collect();
        hashes.sort_unstable();
        let mut lengths = [0; 256];
        for text in texts {
            if let Some(&first) = text.as_bytes().first() {
                lengths[usize::from(first)] |= length_bit(text.as_bytes());
            }
        }
        Self {
            texts,
            lengths,
            found: hashes.iter().map(|_| AtomicBool::new(false)).collect(),
            hashes,
        }
    }

    pub(crate) fn find<'t>(&self, words: impl Iterator<Item = &'t [u8]>) {
        if self.texts.is_empty() {
            return;
        }
        let may_match =
            |word: &&[u8]| self.lengths[usize::from(word[0])] & length_bit(word) != 0;
        for word in words.filter(may_match) {
            if let Some(found) = self.of(word) {
                found.store(true, Ordering::Relaxed);
            }
        }
    }

    fn of(&self, word: &[u8]) -> Option<&AtomicBool> {
        let hash = name_hash(word);
        let first = self.hashes.partition_point(|&other| other < hash);
        (self.hashes.get(first) == Some(&hash)).then(|| &self.found[first])
    }

    /// The texts that were in no file.
    pub(crate) fn missing(&self) -> Vec<String> {
        let is_missing = |text: &&String| {
            let found = self.of(text.as_bytes());
            found.is_none_or(|found| !found.load(Ordering::Relaxed))
        };
        self.texts.iter().filter(is_missing).cloned().collect()
    }
}

/// Stands for the length of a text. All long ones share a bit.
fn length_bit(text: &[u8]) -> u64 {
    1 << text.len().min(63)
}

#[cfg(test)]
mod tests {
    use super::Needles;

    #[test]
    fn a_text_is_missing_until_a_word_equals_it() {
        let names = ["load".to_owned(), "load_all".to_owned()];
        let needles = Needles::new(&names);
        needles.find([&b"loads"[..], b"loaf", b"load_all"].into_iter());
        assert_eq!(needles.missing(), ["load"]);
    }
}
