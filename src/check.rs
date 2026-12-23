use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use ignore::gitignore::Gitignore;
use xfmt_lint::{Forbidden, Spot};
use xfmt_syntax::Syntax;

use crate::config::covers;

/// A rule that the project wrote for itself.
#[derive(Debug)]
pub(crate) struct Check {
    pub(crate) name: String,
    /// What to print about each place that breaks it.
    pub(crate) message: String,
    /// Where it is in the settings.
    pub(crate) spot: Spot,
    pub(crate) paths: Option<Gitignore>,
    /// Files that may break it.
    pub(crate) allowed: Vec<Gitignore>,
    pub(crate) kind: Kind,
    /// Whether the run came across a file that its paths match.
    pub(crate) has_file: AtomicBool,
}

#[derive(Debug)]
pub(crate) enum Kind {
    Code(Forbidden),
    /// A program and its arguments.
    Script(Vec<String>),
}

impl Check {
    /// Whether a file, by its path from the root and its language, has to pass it. Notes that there
    /// is one.
    pub(crate) fn applies_to(&self, path: &Path, syntax: Option<&Syntax>) -> bool {
        if let Kind::Code(forbidden) = &self.kind
            && !syntax.is_some_and(|syntax| forbidden.reads(syntax))
        {
            return false;
        }
        if !self.is_about(path) {
            return false;
        }
        if !self.has_file() {
            self.has_file.store(true, Ordering::Relaxed);
        }
        matches!(self.kind, Kind::Code(_)) && !self.allows(path)
    }

    pub(crate) fn is_about(&self, path: &Path) -> bool {
        let paths = self.paths.as_ref();
        paths.is_some_and(|paths| covers(paths, path, false))
    }

    pub(crate) fn allows(&self, path: &Path) -> bool {
        self.allowed.iter().any(|paths| covers(paths, path, false))
    }

    pub(crate) fn has_file(&self) -> bool {
        self.has_file.load(Ordering::Relaxed)
    }
}
