use std::{collections::BTreeSet, path::Path};

use ignore::gitignore::Gitignore;
use xfmt_lint::Rule;
use xfmt_syntax::Syntax;

use super::{
    covers,
    languages::{self, Language},
    paths::{Changes, Override, PathSettings},
};

/// What an `xfmt.toml` says about the files of its folder. Its paths start there.
#[derive(Default)]
pub(super) struct Part {
    pub(super) changes: Changes,
    pub(super) languages: Vec<Language>,
    pub(super) overrides: Vec<Override>,
    pub(super) exclude: Option<Gitignore>,
    pub(super) allowances: Vec<Allowance>,
}

pub(super) struct Allowance {
    pub(super) rule: Allowed,
    pub(super) paths: Gitignore,
}

pub(super) enum Allowed {
    Rule(Rule),
    /// A check or a layer of the project.
    Own(String),
}

impl Part {
    pub(super) fn excludes(&self, path: &Path, is_folder: bool) -> bool {
        let exclude = self.exclude.as_ref();
        exclude.is_some_and(|exclude| covers(exclude, path, is_folder))
    }

    /// Adds its settings for a file to those from further out. Without a path, only those for the
    /// language count.
    pub(super) fn apply(
        &self,
        settings: &mut PathSettings,
        file: &Path,
        syntax: Option<&Syntax>,
        path: Option<&Path>,
    ) {
        self.changes.apply(settings);
        if let Some(language) = languages::of(&self.languages, file, syntax) {
            language.changes.apply(settings);
        }
        let Some(path) = path else {
            return;
        };
        for entry in &self.overrides {
            if covers(&entry.paths, path, false) {
                entry.changes.apply(settings);
            }
        }
    }

    pub(super) fn allowed_rules(
        &self,
        file: &Path,
        syntax: Option<&Syntax>,
        path: Option<&Path>,
    ) -> Vec<Rule> {
        let language = languages::of(&self.languages, file, syntax);
        let mut rules = language.map_or_else(Vec::new, |language| language.allowed.clone());
        let Some(path) = path else {
            return rules;
        };
        rules.extend(
            self.allowances
                .iter()
                .filter_map(|allowance| match allowance.rule {
                    Allowed::Rule(rule) if covers(&allowance.paths, path, false) => Some(rule),
                    _ => None,
                }),
        );
        rules
    }

    pub(super) fn allows_own(&self, name: &str, path: &Path) -> bool {
        self.allowances.iter().any(|allowance| {
            matches!(&allowance.rule, Allowed::Own(own) if own == name)
                && covers(&allowance.paths, path, false)
        })
    }
}

/// The names that an `[[allow]]` can have besides those of the rules.
pub(super) type OwnNames = BTreeSet<String>;
