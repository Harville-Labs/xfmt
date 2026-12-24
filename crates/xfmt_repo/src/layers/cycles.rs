//! Finds files that import each other in a circle.

use std::collections::{HashMap, VecDeque};

use xfmt_lint::{Moment, Rule};

use super::graph::{Goal, Graph};
use crate::Problem;

const LONGEST_CHAIN: usize = 8;

/// Reports the shortest circle of each group of files that import each other while they start.
pub(super) fn check(graph: &Graph, problems: &mut Vec<Problem>) {
    let next: Vec<Vec<(usize, usize)>> = graph
        .steps
        .iter()
        .map(|steps| {
            let runs = steps.iter().enumerate();
            let runs = runs.filter(|(_, step)| step.moment == Moment::Start);
            let files = runs.filter_map(|(index, step)| match step.goal {
                Goal::File(file) if graph.is_run(file) => Some((file, index)),
                _ => None,
            });
            files.collect()
        })
        .collect();
    for group in groups(&next) {
        let Some(circle) = shortest(&next, &group) else {
            continue;
        };
        let first = circle.iter().position(|(file, _)| graph.is_checked(*file));
        let Some(first) = first else {
            continue;
        };
        let files = || (0..=circle.len()).map(|at| circle[(first + at) % circle.len()].0);
        let mut names: Vec<_> = files().skip(1).map(|file| graph.path(file)).collect();
        if names.len() > LONGEST_CHAIN {
            names.splice(LONGEST_CHAIN / 2..names.len() - LONGEST_CHAIN / 2, ["..."]);
        }
        let (file, step) = circle[first];
        problems.push(Problem {
            file,
            spot: graph.steps[file][step].spot,
            rule: Rule::ImportCycle,
            subject: String::new(),
            message: format!(
                "This import comes back to this file: {}. Move what both need into a file of its \
                 own.",
                names.join(", which imports ")
            ),
        });
    }
}

/// The groups of files in which each one leads to all others. This is Tarjan's algorithm with a
/// stack of its own.
fn groups(next: &[Vec<(usize, usize)>]) -> Vec<Vec<usize>> {
    const NEW: usize = usize::MAX;
    let mut order = vec![NEW; next.len()];
    let mut lowest = vec![0; next.len()];
    let mut is_open = vec![false; next.len()];
    let mut open = Vec::new();
    let mut groups = Vec::new();
    let mut count = 0;
    for start in 0..next.len() {
        if order[start] != NEW {
            continue;
        }
        let mut calls = vec![(start, 0)];
        while let Some((file, at)) = calls.pop() {
            if at == 0 {
                order[file] = count;
                lowest[file] = count;
                count += 1;
                open.push(file);
                is_open[file] = true;
            }
            if let Some(&(other, _)) = next[file].get(at) {
                calls.push((file, at + 1));
                if order[other] == NEW {
                    calls.push((other, 0));
                } else if is_open[other] {
                    lowest[file] = lowest[file].min(order[other]);
                }
                continue;
            }
            if let Some(&(caller, _)) = calls.last() {
                lowest[caller] = lowest[caller].min(lowest[file]);
            }
            if lowest[file] == order[file] {
                let mut group = Vec::new();
                while let Some(member) = open.pop() {
                    is_open[member] = false;
                    group.push(member);
                    if member == file {
                        break;
                    }
                }
                if group.len() > 1 {
                    group.sort_unstable();
                    groups.push(group);
                }
            }
        }
    }
    groups.sort_unstable();
    groups
}

/// The shortest circle through the first file of a group, as files and the numbers of the imports
/// that lead on.
fn shortest(next: &[Vec<(usize, usize)>], group: &[usize]) -> Option<Vec<(usize, usize)>> {
    let start = *group.first()?;
    let mut from: HashMap<usize, (usize, usize)> = HashMap::new();
    let mut waiting = VecDeque::from([start]);
    while let Some(file) = waiting.pop_front() {
        for &(other, step) in &next[file] {
            if other == start {
                let mut circle = vec![(file, step)];
                let mut at = file;
                while at != start {
                    let (before, step) = *from.get(&at)?;
                    circle.push((before, step));
                    at = before;
                }
                circle.reverse();
                return Some(circle);
            }
            if group.binary_search(&other).is_ok() && !from.contains_key(&other) {
                from.insert(other, (file, step));
                waiting.push_back(other);
            }
        }
    }
    None
}
