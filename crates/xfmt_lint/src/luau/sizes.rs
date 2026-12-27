use xfmt_format::luau::{Id, Kind, Node};

use super::Check;
use crate::{
    Limits, Rule,
    functions::{too_long, too_many},
    nesting,
};

impl Check<'_> {
    pub(super) fn check_sizes(&mut self, limits: Limits) {
        self.check_nesting(limits.nesting);
        if !self.is_test {
            self.check_functions(limits);
        }
    }

    fn check_nesting(&mut self, most: usize) {
        let mut depths = vec![0; self.tree.count()];
        for id in (0..self.tree.count() as Id).rev() {
            let around = self.tree.parent(id).map_or(0, |id| depths[id as usize]);
            let is_block = matches!(
                self.tree.kind(id),
                Node::If
                    | Node::While
                    | Node::Repeat
                    | Node::Do
                    | Node::NumericFor
                    | Node::GenericFor
            );
            let depth = around + usize::from(is_block);
            depths[id as usize] = depth;
            if is_block {
                let start = self.tree.first(id).start as usize;
                nesting::report(depth, most, start, self.findings);
            }
        }
    }

    fn check_functions(&mut self, limits: Limits) {
        let mut lines = vec![0; self.tree.count()];
        for id in 0..self.tree.count() as Id {
            let own = lines[id as usize];
            let is_function = self.tree.is(id, Node::Body);
            let is_too_long = is_function && own > limits.function_lines;
            if is_too_long {
                let message = too_long(own, limits.function_lines);
                self.report_at(Rule::FunctionLength, self.name_of(id), message);
            }
            if is_function {
                self.check_parameters(id, limits.parameters);
            }
            if let Some(parent) = self.tree.parent(id) {
                let is_line = self.tree.is(parent, Node::Block) && self.starts_line(id);
                let inner = if is_too_long { 0 } else { own };
                lines[parent as usize] += inner + usize::from(is_line);
            }
        }
    }

    fn check_parameters(&mut self, body: Id, most: usize) {
        let list = self.tree.child(body, Node::Parameters);
        let parameters = list.map_or(&[][..], |list| self.tree.children(list));
        let is_counted = |&&id: &&Id| {
            let first = self.tree.first(id);
            first.kind == Kind::Name && self.word(self.tree.tokens_of(id).start) != "self"
        };
        let count = parameters.iter().filter(is_counted).count();
        if count > most {
            let message = too_many(count, most);
            self.report_at(Rule::ParameterCount, self.name_of(body), message);
        }
    }

    /// The name of a function, or the word `function` if it has none.
    fn name_of(&self, body: Id) -> u32 {
        self.tree.tokens_of(body).start - 1
    }

    fn starts_line(&self, id: Id) -> bool {
        let start = self.tree.first(id).start as usize;
        self.text.is_blank(self.text.line_start(start)..start)
    }
}
