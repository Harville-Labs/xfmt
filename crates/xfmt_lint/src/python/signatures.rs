use std::ops::Range;

use crate::{Rule, code::word};

use super::Analysis;

const MOST_NAMES: usize = 4;

/// What a function doesn't say about its types.
#[derive(Debug, Clone)]
pub(super) struct Untyped {
    name: usize,
    parameters: Vec<usize>,
    has_return_type: bool,
    returns_value: bool,
}

impl Analysis<'_> {
    pub(super) fn read_signature(
        &self,
        name: usize,
        parameters: Range<usize>,
        end: usize,
        is_method: bool,
    ) -> Option<Box<Untyped>> {
        if !self.requires_types || self.is_test_code {
            return None;
        }
        let mut untyped = Vec::new();
        for (position, part) in self.parts_of_call(parameters.start).iter().enumerate() {
            let mut at = part.start;
            while at < part.end && self.code(at).is(b'*') {
                at += 1;
            }
            let is_receiver =
                position == 0 && is_method && matches!(self.text(at), "self" | "cls" | "mcs");
            let is_named = at < part.end && self.code(at).is_python_name();
            if is_named && !is_receiver && !self.code(at + 1).is(b':') {
                untyped.push(at);
            }
        }
        Some(Box::new(Untyped {
            name,
            parameters: untyped,
            has_return_type: parameters.end + 1 < end,
            returns_value: false,
        }))
    }

    /// Notes that the current function gives something back.
    pub(super) fn note_returned_value(&mut self) {
        let function = self.block().around.function;
        if let Some(block) = function.and_then(|index| self.blocks.get_mut(index))
            && let Some(untyped) = &mut block.untyped
        {
            untyped.returns_value = true;
        }
    }

    pub(super) fn returns_value(&self, at: usize, end: usize) -> bool {
        self.code(at) == word::RETURN
            && at + 1 < end
            && !(at + 2 == end && self.code(at + 1) == word::NONE)
    }

    pub(super) fn check_signature(&mut self, untyped: &Untyped) {
        let lacks_return = untyped.returns_value && !untyped.has_return_type;
        let mut missing: Vec<_> = untyped
            .parameters
            .iter()
            .take(MOST_NAMES)
            .map(|&parameter| format!("`{}`", self.text(parameter)))
            .collect();
        let rest = untyped.parameters.len().saturating_sub(MOST_NAMES);
        if rest > 0 {
            missing.push(format!("{rest} more"));
        }
        if lacks_return {
            missing.push("what it returns".to_owned());
        }
        if missing.is_empty() {
            return;
        }
        let name = self.text(untyped.name);
        let message = format!(
            "`{name}` has no types for: {}. Add them, so that a type checker can check every call.",
            missing.join(", ")
        );
        self.report(Rule::MissingTypes, untyped.name, message);
    }
}
