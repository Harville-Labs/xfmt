use std::{
    array,
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    sync::{PoisonError, RwLock},
};

const SHARDS: usize = 32;

/// Remembers answers for texts. Many threads can ask at once, and one that works out an answer
/// doesn't hold up the others.
pub struct Cache<T> {
    hasher: RandomState,
    shards: [RwLock<HashMap<String, T>>; SHARDS],
}

impl<T> Default for Cache<T> {
    fn default() -> Self {
        Self {
            hasher: RandomState::new(),
            shards: array::from_fn(|_| RwLock::default()),
        }
    }
}

impl<T: Clone> Cache<T> {
    /// Returns the answer for a text, which has to be the same whenever it is worked out.
    pub fn get(&self, key: &str, answer: impl FnOnce() -> T) -> T {
        let hash = self.hasher.hash_one(key);
        let shard = &self.shards[usize::from(hash.to_le_bytes()[0]) % SHARDS];
        let known = shard.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = known.get(key) {
            return known.clone();
        }
        drop(known);
        let answer = answer();
        let mut shard = shard.write().unwrap_or_else(PoisonError::into_inner);
        shard.insert(key.to_owned(), answer.clone());
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::Cache;

    #[test]
    fn an_answer_is_worked_out_once() {
        let cache = Cache::default();
        assert_eq!(cache.get("a", || 1), 1);
        assert_eq!(cache.get("a", || 2), 1);
        assert_eq!(cache.get("b", || 3), 3);
    }
}
