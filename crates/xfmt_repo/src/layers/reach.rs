//! Finds the shortest way from a file to a module that it should not reach.

use std::collections::VecDeque;

use xfmt_lint::Moment;

use super::{
    Modules,
    graph::{Goal, Graph, Step},
};

/// How to get on from a file or a Go package.
#[derive(Clone, Copy)]
enum Next {
    /// Its import with this number is the end.
    End(usize),
    Import(usize),
    /// This file of the package.
    Inside(usize),
}

/// The way from each file outside a layer to the nearest module that the layer never imports.
pub(super) struct Reach<'a> {
    graph: &'a Graph<'a>,
    next: Vec<Option<Next>>,
}

impl<'a> Reach<'a> {
    pub(super) fn new(graph: &'a Graph<'a>, is_own: &[bool], never: &Modules) -> Self {
        let files = graph.steps.len();
        let count = files + graph.packages.list.len();
        let mut next = vec![None; count];
        let mut importers: Vec<Vec<(usize, usize)>> = vec![Vec::new(); count];
        let mut waiting = VecDeque::new();
        for (file, steps) in graph.steps.iter().enumerate() {
            if is_own[file] {
                continue;
            }
            for (index, step) in steps.iter().enumerate() {
                if step.moment == Moment::Never {
                    continue;
                }
                if next[file].is_none() && graph.holds(never, file, step) {
                    next[file] = Some(Next::End(index));
                    waiting.push_back(file);
                }
                if let Some(node) = node_of(files, &step.goal) {
                    importers[node].push((file, index));
                }
            }
        }
        let mut package_of = vec![None; files];
        for (package, (_, members)) in graph.packages.list.iter().enumerate() {
            for &file in members {
                package_of[file] = Some(package);
            }
        }
        while let Some(node) = waiting.pop_front() {
            for &(file, index) in &importers[node] {
                if next[file].is_none() {
                    next[file] = Some(Next::Import(index));
                    waiting.push_back(file);
                }
            }
            if node < files
                && let Some(package) = package_of[node]
                && next[files + package].is_none()
            {
                next[files + package] = Some(Next::Inside(node));
                waiting.push_back(files + package);
            }
        }
        Self { graph, next }
    }

    /// The files between an import and the end, and the end itself, by their names.
    pub(super) fn chain(&self, step: &'a Step) -> Option<Vec<String>> {
        let files = self.graph.steps.len();
        let mut chain = Vec::new();
        let mut step = step;
        loop {
            let passed_by = step.passed_by.iter();
            chain.extend(passed_by.map(|&file| self.graph.path(file).to_owned()));
            let mut node = node_of(files, &step.goal)?;
            if let Some(Next::Inside(file)) = self.next[node] {
                node = file;
            }
            let next = self.next[node]?;
            chain.push(self.graph.path(node).to_owned());
            let (Next::End(index) | Next::Import(index)) = next else {
                return None;
            };
            step = &self.graph.steps[node][index];
            if matches!(next, Next::End(_)) {
                chain.push(self.graph.name(step).to_owned());
                return Some(chain);
            }
        }
    }
}

fn node_of(files: usize, goal: &Goal) -> Option<usize> {
    match goal {
        Goal::File(file) => Some(*file),
        Goal::Package(package) => Some(files + package),
        Goal::Place(_) | Goal::Outside => None,
    }
}
