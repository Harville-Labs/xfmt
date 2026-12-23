use memchr::memchr_iter;
use xfmt_format::go::{At, Id, List, Node};

use super::Check;
use crate::{
    Finding, Limits, Message, Rule,
    functions::{too_long, too_many},
};

impl Check<'_> {
    /// Reports a function that is too long or takes too much.
    pub(super) fn check_size(&mut self, name: At, signature: Id, body: Id, limits: Limits) {
        if self.place.holds_test_code {
            return;
        }
        let parameters = self.count_parameters(signature);
        if parameters > limits.parameters {
            let message = too_many(parameters, limits.parameters);
            self.report_at(Rule::ParameterCount, name, message);
        }
        let text = self.source_of(body);
        if memchr_iter(b'\n', text.as_bytes()).count() <= limits.function_lines {
            return;
        }
        let lines = self.count_lines(body);
        if lines > limits.function_lines {
            let message = too_long(lines, limits.function_lines);
            self.report_at(Rule::FunctionLength, name, message);
        }
    }

    fn count_parameters(&self, signature: Id) -> usize {
        let Node::Signature { parameters, .. } = self.tree().node(signature) else {
            return 0;
        };
        let Node::Parameters { fields, .. } = self.tree().node(parameters) else {
            return 0;
        };
        let count = |&field: &Id| match self.tree().node(field) {
            Node::Field { names, .. } => names.len().max(1),
            _ => 1,
        };
        self.items(fields).iter().map(count).sum()
    }

    /// How many lines start a statement or a `case`.
    fn count_lines(&self, body: Id) -> usize {
        let mut lines = 0;
        let mut children = Vec::new();
        let mut waiting = vec![body];
        while let Some(id) = waiting.pop() {
            if let Some(statements) = self.statements(id) {
                let starts_line = |&&id: &&Id| self.starts_line(id);
                lines += self.items(statements).iter().filter(starts_line).count();
            }
            children.clear();
            self.tree().children(id, &mut children);
            waiting.extend(&children);
        }
        lines
    }

    fn statements(&self, id: Id) -> Option<List> {
        match self.tree().node(id) {
            Node::Block(list) => Some(list),
            Node::Case { body, .. } | Node::Communication { body, .. } => Some(body),
            _ => None,
        }
    }

    fn starts_line(&self, id: Id) -> bool {
        let before = self.source[..self.start(id)].bytes().rev();
        let mut before = before.skip_while(|byte| matches!(byte, b' ' | b'\t'));
        before.next().is_none_or(|byte| byte == b'\n')
            && !matches!(self.tree().node(id), Node::Empty { .. })
    }

    pub(super) fn report_at(&mut self, rule: Rule, at: At, message: impl Into<Message>) {
        let start = self.file.tokens()[at.index()].start as usize;
        self.findings.push(Finding::new(rule, start, message));
    }
}
