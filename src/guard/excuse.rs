use std::path::{Path, PathBuf};

/// What a line of a commit message starts with to say that a weaker check is meant.
pub(super) const MARK: &str = "Weakened-check:";

/// The files and folders whose checks may get weaker, because a commit gives a reason.
pub(super) struct Excuses(Vec<PathBuf>);

impl Excuses {
    pub(super) fn read(messages: &str) -> Self {
        let lines = messages.lines();
        let paths = lines.filter_map(|line| {
            let excuse = line.trim().strip_prefix(MARK)?;
            let (path, reason) = excuse.trim().split_once(char::is_whitespace)?;
            let path = path.trim_matches(['`', ':']).trim_start_matches("./");
            let has_reason = reason.chars().any(char::is_alphabetic);
            (has_reason && !path.is_empty()).then(|| PathBuf::from(path))
        });
        Self(paths.collect())
    }

    pub(super) fn cover(&self, path: &Path) -> bool {
        self.0.iter().any(|excused| path.starts_with(excused))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Excuses;

    #[test]
    fn an_excuse_needs_a_path_and_a_reason() {
        let messages = "fix: a\n\nWeakened-check: tests/a.py The export is gone.\nWeakened-check: tests/b.py\nWeakened-check: old/ -\nWeakened-check: `web/`: It moved.\n";
        let excuses = Excuses::read(messages);
        assert!(excuses.cover(Path::new("tests/a.py")));
        assert!(excuses.cover(Path::new("web/a/b.ts")));
        for other in ["tests/b.py", "tests/a.pyi", "old/a.py"] {
            assert!(!excuses.cover(Path::new(other)), "{other}");
        }
    }
}
