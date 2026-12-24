use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};

use crate::{fixes::fixed, support::findings};

const LIMIT: Duration = Duration::from_secs(10);

fn processor_time() -> Duration {
    clock_gettime(ClockId::ThreadCPUTime).try_into().unwrap()
}

pub fn finishes(path: &str, source: &str) {
    let start = processor_time();
    findings(path, source);
    let taken = processor_time() - start;
    assert!(taken < LIMIT, "{path} took {taken:?}: {}", &source[..40]);
}

/// Fixes the source and checks that both the edits and what they leave behind are read in time.
pub fn is_fixed_in_time(path: &str, source: &str) {
    let start = processor_time();
    fixed(path, source);
    let taken = processor_time() - start;
    assert!(taken < LIMIT, "{path} took {taken:?}: {}", &source[..40]);
}
