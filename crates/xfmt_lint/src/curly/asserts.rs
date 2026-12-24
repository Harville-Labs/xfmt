use memchr::memmem;

use crate::{Rule, code::Code};

use super::Analysis;

const ASSERT: &str = "`NDEBUG` removes the whole `assert`, so a release build never does this. Do it on its own line, and assert the result.";

const LONGEST_ASSERT: usize = 256;

/// Functions that are called for what they do.
const ACTS: &[&str] = &[
    "fclose", "fread", "fwrite", "fflush", "fputs", "fgets", "fseek", "scanf", "sscanf", "fscanf",
    "snprintf", "read", "write", "close", "unlink", "rename", "mkdir", "munmap", "setenv",
    "sem_wait", "sem_post",
];
/// Methods of C++ containers that change them.
const CHANGES: &[&str] = &["insert", "emplace", "try_emplace", "erase", "fetch_add"];

impl Analysis<'_> {
    pub(super) fn check_effects_in_assert(&mut self, index: usize) {
        let Some(close) = self.close_of(index + 1) else {
            return;
        };
        let inside = index + 2..close.min(index + LONGEST_ASSERT);
        let has_effect = inside.clone().any(|at| self.changes_something(at))
            && !inside.clone().any(|at| self.code(at).is(b'{'));
        if !has_effect {
            return;
        }
        let range = self.tokens[index].start()..self.tokens[close].end();
        let source = self.input.source;
        let keeps_asserts = *self
            .state
            .keeps_asserts
            .get_or_init(|| memmem::find(source, b"undef NDEBUG").is_some());
        if !keeps_asserts && !self.is_test(index) && !self.input.layout.has_comment(range) {
            self.report(Rule::UnsafeAssert, index, ASSERT);
        }
    }

    fn changes_something(&self, at: usize) -> bool {
        let code = self.code(at);
        if code.is_word() {
            if !self.code(at + 1).is(b'(') {
                return false;
            }
            let name = self.text(at);
            return if self.is_member(at) {
                CHANGES.contains(&name)
            } else {
                ACTS.contains(&name) || name.starts_with("pthread_mutex_")
            };
        }
        let is_step = code.is_any(b"+-")
            && self.code(at + 1) == code
            && self.tokens[at].end() == self.tokens[at + 1].start();
        is_step || code.is(b'=') || code == Code::UPDATE
    }
}
