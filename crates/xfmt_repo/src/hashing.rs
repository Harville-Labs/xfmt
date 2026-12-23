//! Sets of numbers that are hashes already.

use std::{
    collections::HashSet,
    hash::{BuildHasherDefault, Hasher},
};

const SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;

/// Spreads a number over the whole hash, which is enough for one that is a hash itself.
#[derive(Default)]
pub struct Spread(u64);

impl Hasher for Spread {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u32(byte.into());
        }
    }

    fn write_u32(&mut self, number: u32) {
        let mixed = (self.0 ^ u64::from(number)).wrapping_mul(SPREAD);
        self.0 = mixed ^ (mixed >> 32);
    }
}

/// A set of the hashes of names.
pub type Numbers = HashSet<u32, BuildHasherDefault<Spread>>;
