//! Finds functions that say the same as another one.

use std::{collections::BTreeMap, path::Path};

use xfmt_lint::{Function, Rule};

use crate::{Known, Problem};

/// How many copies from one file are reported as one.
const FEW: usize = 3;

struct Copy<'a> {
    file: usize,
    function: &'a Function,
    original_file: usize,
    original: &'a Function,
}

pub(crate) fn check(files: &[Known], problems: &mut Vec<Problem>) {
    let mut functions = Vec::new();
    for (index, file) in files.iter().enumerate() {
        if file.is_checked && !file.summary.is_sample {
            let found = file.summary.functions.iter();
            functions.extend(found.map(|function| (function.shape, index, function)));
        }
    }
    functions.sort_unstable_by_key(|&(shape, file, function)| (shape, file, function.spot));
    let mut copies = Vec::new();
    for group in functions.chunk_by(|left, right| left.0 == right.0) {
        let of = |&(_, file, function): &(u64, usize, &Function)| (file, function.name);
        let first = &group[0];
        let second = group.iter().position(|other| of(other) != of(first));
        for (at, copy) in group.iter().enumerate().skip(1) {
            let original = if of(copy) == of(first) {
                second.filter(|&second| second < at)
            } else {
                Some(0)
            };
            copies.extend(original.map(|original| Copy {
                file: copy.1,
                function: copy.2,
                original_file: group[original].1,
                original: group[original].2,
            }));
        }
    }
    copies.sort_unstable_by_key(|copy| (copy.file, copy.function.spot));
    for group in copies.chunk_by(|left, right| left.file == right.file) {
        report(files, group, problems);
    }
}

/// Reports the copies in one file. A function inside a copy is part of it.
fn report(files: &[Known], copies: &[Copy], problems: &mut Vec<Problem>) {
    let mut last_line = 0;
    let mut by_original: BTreeMap<usize, Vec<&Copy>> = BTreeMap::new();
    for copy in copies {
        if copy.function.last_line > last_line {
            last_line = copy.function.last_line;
            by_original
                .entry(copy.original_file)
                .or_default()
                .push(copy);
        }
    }
    for (original, copies) in by_original {
        let path = shown(&files[original].shown);
        if copies.len() >= FEW && original != copies[0].file {
            let message = format!(
                "This and {} other functions here are copies of the ones in {path}. Keep one of \
                 each and import it.",
                copies.len() - 1
            );
            problems.push(problem(copies[0], message));
            continue;
        }
        for copy in copies {
            let place = format!("{path}:{}", copy.original.spot.line);
            let message =
                format!("Does the same as the function at {place}. Keep one and call it.");
            problems.push(problem(copy, message));
        }
    }
}

fn problem(copy: &Copy, message: String) -> Problem {
    Problem {
        file: copy.file,
        spot: copy.function.spot,
        rule: Rule::CopiedCode,
        subject: String::new(),
        message,
    }
}

fn shown(path: &Path) -> std::path::Display<'_> {
    path.strip_prefix(".").unwrap_or(path).display()
}
