use std::{
    ops::Range,
    panic::resume_unwind,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

/// How much work comes in one piece. A thread has to be worth its start, and the pieces have to
/// be small enough for all threads to end at about the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// Each number leads to a file or folder on the disk.
    Reads = 4,
    /// Each number leads to something in memory.
    Looks = 64,
}

/// Splits the numbers up to `count` into pieces, works on them with all cores, and returns the
/// results in order.
pub fn in_parallel<T: Send>(
    count: usize,
    size: Work,
    work: impl Fn(Range<usize>) -> T + Sync,
) -> Vec<T> {
    let size = size as usize;
    let pieces = count.div_ceil(size);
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
            let start = piece * size;
            let result = work(start..count.min(start + size));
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

/// Does two things at once.
pub(crate) fn beside<A: Send, B>(
    first: impl FnOnce() -> A + Send,
    second: impl FnOnce() -> B,
) -> (A, B) {
    thread::scope(|scope| {
        let first = scope.spawn(first);
        let second = second();
        let first = first.join();
        (first.unwrap_or_else(|panic| resume_unwind(panic)), second)
    })
}

#[cfg(test)]
mod tests {
    use super::{Work, in_parallel};

    #[test]
    fn results_come_in_order_and_cover_every_number() {
        let pieces = in_parallel(1000, Work::Looks, |range| range.collect::<Vec<_>>());
        assert_eq!(pieces.concat(), (0..1000).collect::<Vec<_>>());
        assert!(in_parallel(0, Work::Reads, |range| range.len()).is_empty());
    }
}
