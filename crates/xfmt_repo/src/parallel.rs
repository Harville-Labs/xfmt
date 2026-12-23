use std::{
    ops::Range,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

/// How many pieces of work make another thread worth its start.
const PIECE: usize = 64;

/// Splits the numbers up to `count` into pieces, works on them with all cores, and returns the
/// results in order.
pub fn in_parallel<T: Send>(count: usize, work: impl Fn(Range<usize>) -> T + Sync) -> Vec<T> {
    let pieces = count.div_ceil(PIECE);
    let threads = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(pieces);
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(pieces));
    let run = || {
        loop {
            let piece = next.fetch_add(1, Ordering::Relaxed);
            if piece >= pieces {
                return;
            }
            let start = piece * PIECE;
            let result = work(start..count.min(start + PIECE));
            let mut results = results.lock().unwrap_or_else(PoisonError::into_inner);
            results.push((piece, result));
        }
    };
    thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(run);
        }
        run();
    });
    let mut results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    results.sort_unstable_by_key(|(piece, _)| *piece);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::in_parallel;

    #[test]
    fn results_come_in_order_and_cover_every_number() {
        let pieces = in_parallel(1000, |range| range.collect::<Vec<_>>());
        assert_eq!(pieces.concat(), (0..1000).collect::<Vec<_>>());
        assert!(in_parallel(0, |range| range.len()).is_empty());
    }
}
