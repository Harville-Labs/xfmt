use memchr::memmem;

use crate::{Rule, code::word};

use super::Analysis;

const UNPACKED: &str =
    "A file in this archive can overwrite any file outside the folder. Pass `filter=\"data\"`.";
/// From this version on, `filter="data"` is the default.
const FIRST_SAFE: u32 = 14;
const FARTHEST_OPEN: usize = 1024;
const LONGEST_OPEN: usize = 64;

impl Analysis<'_> {
    /// Checks `archive.extractall(...)` on a tar file.
    pub(super) fn check_unpacking(&mut self, member: usize) {
        let is_unsafe = member > 1
            && !self.is_test_code
            && self.interner.knows(b"tarfile")
            && !self.has_argument(member + 1, "filter")
            && self.is_tar(member - 2)
            && !self.asks_for_filters()
            && self
                .oldest_python()
                .is_none_or(|oldest| oldest < FIRST_SAFE);
        if is_unsafe {
            self.report(Rule::UnsafeExtract, member, UNPACKED);
        }
    }

    /// Whether the file looks for `tarfile.data_filter`, which old releases of Python lack.
    fn asks_for_filters(&mut self) -> bool {
        let source = self.source;
        *self
            .asks_for_filters
            .get_or_insert_with(|| memmem::find(source, b"data_filter").is_some())
    }

    fn is_tar(&self, value: usize) -> bool {
        let is_tarfile = |index: usize| matches!(self.text(index), "tarfile" | "TarFile");
        if self.code(value).is(b')') {
            let first = value.saturating_sub(LONGEST_OPEN);
            let open = (first..value)
                .rev()
                .find(|&at| self.code(at).is(b'(') && self.brackets.close_of(at) == value);
            return open.is_some_and(|open| (open.saturating_sub(3)..open).any(is_tarfile));
        }
        let name = self.code(value);
        for at in (value.saturating_sub(FARTHEST_OPEN)..value).rev() {
            if self.code(at) != name {
                continue;
            }
            if at > 0 && self.code(at - 1) == word::AS {
                let first = at.saturating_sub(LONGEST_OPEN);
                let mut before = (first..at).rev();
                let start = before.find(|&index| self.code(index) == word::WITH);
                return (start.unwrap_or(first)..at).any(is_tarfile);
            }
            let next = self.code(at + 1);
            let is_set = next.is_any(b"=:") && (next.is(b':') || self.tokens[at].starts_line());
            if is_set {
                return (at + 2..(at + 8).min(value)).any(is_tarfile);
            }
        }
        self.text(value).to_ascii_lowercase().contains("tar")
    }
}
