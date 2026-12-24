//! Finds functions that stand next to an older or newer version of themselves.

use xfmt_lint::{Rule, Version};

use crate::{Problem, conventions::is_test, dead::Repository};

pub(crate) fn check(repository: &Repository, problems: &mut Vec<Problem>) {
    for (file, known) in repository.tree.files.iter().enumerate() {
        let versions = &known.summary.versions;
        let is_quiet = versions.is_empty() || !known.is_checked || known.summary.is_sample;
        if is_quiet || is_test(&known.path) || repository.is_library(known) {
            continue;
        }
        problems.extend(versions.iter().map(|version| Problem {
            file,
            spot: version.spot,
            rule: Rule::DuplicateVersion,
            subject: version.name.clone(),
            message: describe(version),
        }));
    }
}

fn describe(version: &Version) -> String {
    let name = &version.name;
    if let Some(other) = &version.alias_of {
        return format!(
            "`{name}` is only an old name for `{other}`. Use `{other}` everywhere, and delete `{name}`."
        );
    }
    format!(
        "`{name}` is another version of the function next to it. Move every caller to the right one, delete the other, and keep the plain name."
    )
}
