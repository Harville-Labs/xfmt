use std::hash::{BuildHasher, RandomState};

use xfmt_syntax::Notation;

use super::{BYTE_ORDER_MARK, MAX_DEPTH, reader::Reader};
use crate::{Unformattable, mistakes::Mistake};

/// Objects with more keys than this are searched by hash.
const FEW: usize = 12;

/// A key without its quotes and where it starts.
type Key<'a> = (&'a [u8], usize);

/// Reports keys that are set twice in one object, where most readers drop the first value.
pub(crate) fn find_mistakes<R: FnMut(Mistake, usize)>(
    source: &[u8],
    notation: Notation,
    report: &mut R,
) -> Result<(), Unformattable> {
    let at = if source.starts_with(BYTE_ORDER_MARK) {
        BYTE_ORDER_MARK.len()
    } else {
        0
    };
    let mut reader = Reader {
        source,
        at,
        notation,
    };
    let mut keys: Vec<Key> = Vec::new();
    let mut objects: Vec<Option<usize>> = Vec::new();
    let mut expects_key = false;
    loop {
        reader.skip_space();
        let start = reader.at;
        let Some(byte) = reader.peek() else {
            return Ok(());
        };
        match byte {
            b'/' => {
                reader.comment()?;
                continue;
            }
            b'{' | b'[' => {
                if objects.len() == MAX_DEPTH {
                    return Ok(());
                }
                objects.push((byte == b'{').then_some(keys.len()));
            }
            b'}' | b']' => {
                if let Some(first) = objects.pop().flatten() {
                    find_twins(&keys[first..], report);
                    keys.truncate(first);
                }
            }
            b',' | b':' => {}
            _ if expects_key => {
                let key = reader.key()?;
                keys.push((unquoted(key), start));
                expects_key = false;
                continue;
            }
            _ => {
                reader.scalar()?;
                continue;
            }
        }
        reader.at += 1;
        expects_key = byte == b'{' || (byte == b',' && matches!(objects.last(), Some(Some(_))));
    }
}

fn unquoted(key: &[u8]) -> &[u8] {
    match key {
        [b'"' | b'\'', inside @ .., _] => inside,
        _ => key,
    }
}

/// Whether a key is a common way to write a comment, which npm allows several times.
fn is_comment(key: &[u8]) -> bool {
    key.starts_with(b"//") || matches!(key, b"#" | b"_comment" | b"$comment")
}

fn find_twins<R: FnMut(Mistake, usize)>(keys: &[Key], report: &mut R) {
    if keys.len() <= FEW {
        for (index, &(key, place)) in keys.iter().enumerate() {
            if keys[..index].iter().any(|&(other, _)| other == key) && !is_comment(key) {
                report(Mistake::DuplicateKey, place);
            }
        }
        return;
    }
    let hasher = RandomState::new();
    let mut hashes: Vec<(u64, u32)> = keys
        .iter()
        .zip(0..)
        .map(|(&(key, _), index)| (hasher.hash_one(key), index))
        .collect();
    hashes.sort_unstable();
    let mut start = 0;
    for group in hashes.chunk_by(|a, b| a.0 == b.0) {
        for (offset, &(_, index)) in group.iter().enumerate().skip(1) {
            let (key, place) = keys[index as usize];
            let is_twin = hashes[start..start + offset]
                .iter()
                .any(|&(_, other)| keys[other as usize].0 == key);
            if is_twin && !is_comment(key) {
                report(Mistake::DuplicateKey, place);
            }
        }
        start += group.len();
    }
}
