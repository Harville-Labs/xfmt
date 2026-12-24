//! Finds tests that a branch deleted, turned off, or took assertions out of.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use xfmt_lint::{Case, Cases, name_hash};

use super::{Found, START, Weakening};

/// How many names a message lists.
const MOST_NAMES: usize = 3;
/// Words of a check that only makes sure that the test itself could go on.
const PLUMBING: &[&str] = &[
    "Error", "Errorf", "Fail", "FailNow", "Fatal", "Fatalf", "NoError", "assert", "b", "err", "f",
    "ok", "require", "t",
];

/// A file with code, before and after.
pub(super) struct File {
    pub(super) path: PathBuf,
    pub(super) is_for_tests: bool,
    pub(super) old: Option<Cases>,
    pub(super) new: Option<Cases>,
}

/// The words of a branch, to find out where the content of a test went.
struct Words<'a> {
    /// In code that is not a test, before the branch and in files that it changed.
    old_code: HashSet<u32>,
    /// In all code of the repository now.
    code: &'a HashSet<u32>,
    /// In tests that were there before, and still are.
    kept: HashSet<u32>,
    /// In the tests of the changed files now, unless the branch turned them off.
    tests: HashSet<u32>,
    /// In test code outside of tests, only now.
    helpers: HashSet<u32>,
}

/// An old test, with what became of it.
struct Pair<'a> {
    file: usize,
    old: &'a Case,
    /// The new test and the file that it is in.
    new: Option<(usize, &'a Case)>,
}

pub(super) fn check(files: &[File], code: &HashSet<u32>, found: &mut Found) {
    let pairs = pair(files);
    let words = Words::new(files, &pairs, code);
    let taken: HashSet<*const Case> = pairs
        .iter()
        .filter_map(|pair| pair.new.map(|(_, case)| std::ptr::from_ref(case)))
        .collect();
    let fresh: Vec<&Case> = files
        .iter()
        .flat_map(new_cases)
        .filter(|case| !taken.contains(&std::ptr::from_ref(*case)))
        .collect();
    let mut gone: Vec<Vec<&str>> = vec![Vec::new(); files.len()];
    let mut kept_in: Vec<HashSet<u32>> = vec![HashSet::new(); files.len()];
    for pair in pairs.iter().filter(|pair| pair.new.is_some()) {
        kept_in[pair.file].extend(&pair.old.words);
    }
    for pair in &pairs {
        let Some((file, new)) = pair.new else {
            if !pair.old.is_skipped && words.miss(pair.old, &kept_in[pair.file]) {
                gone[pair.file].push(&pair.old.name);
            }
            continue;
        };
        if pair.old.is_skipped {
            continue;
        }
        let message = if new.is_skipped {
            Some(format!("The test `{}` no longer counts.", new.name))
        } else {
            let lost = words.lost(pair.old, new, &fresh);
            (lost > 0).then(|| {
                let checks = if lost == 1 { "check" } else { "checks" };
                format!("The test `{}` lost {lost} {checks}.", new.name)
            })
        };
        let list = found.entry(files[file].path.clone()).or_default();
        list.extend(message.map(|message| Weakening::at(new.spot, message)));
    }
    for (file, names) in files.iter().zip(gone) {
        if !names.is_empty() {
            let list = found.entry(file.path.clone()).or_default();
            list.push(Weakening::at(START, describe(&names)));
        }
    }
}

fn describe(names: &[&str]) -> String {
    let shown: Vec<_> = names.iter().take(MOST_NAMES).collect();
    let shown: Vec<_> = shown.iter().map(|name| format!("`{name}`")).collect();
    match names.len() {
        1 => format!("The test {} is gone.", shown[0]),
        count if count > MOST_NAMES => {
            format!("{count} tests are gone, such as {}.", shown.join(", "))
        }
        2 => format!("The tests {} are gone.", shown.join(" and ")),
        _ => format!("The tests {} are gone.", shown.join(", ")),
    }
}

fn new_cases(file: &File) -> &[Case] {
    file.new.as_ref().map_or(&[], |cases| &cases.list)
}

fn old_cases(file: &File) -> &[Case] {
    file.old.as_ref().map_or(&[], |cases| &cases.list)
}

/// The name of a test without its groups.
fn leaf(name: &str) -> &str {
    let title = name.rsplit(" > ").next().unwrap_or(name);
    let is_path = !title.contains(' ');
    let method = title.rsplit('.').next().filter(|_| is_path);
    method.unwrap_or(title)
}

/// Finds each old test again, in the same file or in another one that changed.
fn pair(files: &[File]) -> Vec<Pair<'_>> {
    let mut pairs = Vec::new();
    let mut moved: HashMap<&str, Vec<(usize, &Case)>> = HashMap::new();
    for (index, file) in files.iter().enumerate() {
        let mut by_name: HashMap<&str, Vec<&Case>> = HashMap::new();
        for case in new_cases(file).iter().rev() {
            by_name.entry(&case.name).or_default().push(case);
        }
        for old in old_cases(file) {
            let same = by_name.get_mut(old.name.as_str()).and_then(Vec::pop);
            pairs.push(Pair {
                file: index,
                old,
                new: same.map(|case| (index, case)),
            });
        }
        for case in by_name.into_values().flatten() {
            let others = moved.entry(leaf(&case.name)).or_default();
            others.push((index, case));
        }
    }
    for pair in pairs.iter_mut().filter(|pair| pair.new.is_none()) {
        let others = moved.get_mut(leaf(&pair.old.name));
        pair.new = others.and_then(|others| {
            let shares = |case: &Case| count_shared(&case.words, &pair.old.words);
            let nearest = (0..others.len()).max_by_key(|&at| shares(others[at].1))?;
            let is_same = shares(others[nearest].1) * 2 >= pair.old.words.len();
            is_same.then(|| others.swap_remove(nearest))
        });
    }
    pairs
}

fn count_shared(left: &[u32], right: &[u32]) -> usize {
    let is_shared = |word: &&u32| right.binary_search(word).is_ok();
    left.iter().filter(is_shared).count()
}

impl<'a> Words<'a> {
    fn new(files: &[File], pairs: &[Pair], code: &'a HashSet<u32>) -> Self {
        let mut words = Self {
            old_code: HashSet::new(),
            code,
            kept: HashSet::new(),
            tests: HashSet::new(),
            helpers: HashSet::new(),
        };
        let mut old_helpers: HashSet<u32> = HashSet::new();
        for file in files {
            let old = file.old.iter().flat_map(|cases| &cases.rest);
            let new = file.new.iter().flat_map(|cases| &cases.rest);
            if file.is_for_tests {
                old_helpers.extend(old);
                words.helpers.extend(new);
            } else {
                words.old_code.extend(old);
            }
            let new = new_cases(file).iter().filter(|case| !case.is_skipped);
            words.tests.extend(new.flat_map(|case| &case.words));
        }
        words.tests.extend(&words.helpers);
        words.helpers.retain(|word| !old_helpers.contains(word));
        let kept = pairs.iter().filter(|pair| pair.new.is_some());
        words.kept.extend(kept.flat_map(|pair| &pair.old.words));
        words
    }

    /// Whether nothing in the tests has what a deleted one was about, and the code still does.
    fn miss(&self, old: &Case, kept_in_file: &HashSet<u32>) -> bool {
        let own = old.words.iter().filter(|word| !kept_in_file.contains(word));
        let own: Vec<_> = own.collect();
        let found = own.iter().filter(|word| self.tests.contains(word)).count();
        found * 2 < own.len() && !self.is_about_gone_code(&old.words, &self.kept)
    }

    /// Whether some code that the words name was deleted, and not only got another name.
    /// `elsewhere` has the words of tests that would still name it.
    fn is_about_gone_code(&self, words: &[u32], elsewhere: &HashSet<u32>) -> bool {
        words.iter().any(|word| {
            self.old_code.contains(word) && !self.code.contains(word) && !elsewhere.contains(word)
        })
    }

    /// How many checks a test has less, apart from those that went somewhere else.
    fn lost(&self, old: &Case, new: &Case, fresh: &[&Case]) -> usize {
        let mut added: Vec<&Vec<u32>> = checks(new).collect();
        let mut removed = Vec::new();
        for check in checks(old) {
            match added.iter().position(|other| *other == check) {
                Some(same) => {
                    added.swap_remove(same);
                }
                None => removed.push(check),
            }
        }
        let loss = removed.len().saturating_sub(added.len());
        if loss == 0 || self.calls_new_helper(old, new) {
            return 0;
        }
        let merged: HashSet<u32> = added.iter().copied().flatten().copied().collect();
        let is_elsewhere = |check: &Vec<u32>| {
            let mut others = fresh.iter().flat_map(|case| checks(case));
            let kept = check.iter().filter(|word| merged.contains(word));
            kept.count() * 3 >= check.len() * 2
                || others.any(|other| count_shared(other, check) * 3 >= check.len() * 2)
                || self.is_about_gone_code(check, &self.tests)
        };
        let lost = removed.iter().filter(|check| !is_elsewhere(check));
        lost.count().min(loss)
    }

    /// Whether a test uses something that the branch added to the test code around it.
    fn calls_new_helper(&self, old: &Case, new: &Case) -> bool {
        let is_new = |word: &&u32| old.words.binary_search(word).is_err();
        let mut words = new.words.iter().filter(is_new);
        words.any(|word| self.helpers.contains(word))
    }
}

/// The checks of a test that say something about the code.
fn checks(case: &Case) -> impl Iterator<Item = &Vec<u32>> {
    let plumbing: HashSet<u32> = PLUMBING
        .iter()
        .map(|word| name_hash(word.as_bytes()))
        .collect();
    let says_something = move |check: &&Vec<u32>| !check.iter().all(|word| plumbing.contains(word));
    case.assertions.iter().filter(says_something)
}
