use std::ops::Range;

use crate::code::word;

use super::{
    Analysis,
    blocks::{BlockKind, Size},
    expression::Mode,
    names::{BindingKind, ScopeKind, Use},
    outline::Outline,
};

impl Analysis<'_> {
    pub(super) fn function(
        &mut self,
        at: usize,
        keyword: usize,
        outline: &Outline,
        is_overload: bool,
    ) {
        let name = keyword + 1;
        let outer = self.names.current;
        let mut open = name + 1;
        if self.code(open).is(b'[') {
            open = self.type_parameters(open);
        }
        if !self.code(name).is_word() || !self.code(open).is(b'(') {
            self.is_unsure = true;
            return;
        }
        let close = self.brackets.close_of(open);
        let first_parameter = self.parameter_tokens.len();
        self.parameters(open + 1, close);
        self.walk(close + 1, outline.end, Mode::Annotation);
        self.check_unions(close + 1, outline.end);
        self.check_cached_method(outer, open);
        let enclosing = std::mem::replace(&mut self.names.current, outer);
        self.define(name, is_overload);
        self.names.current = enclosing;
        let is_test = self.text(name).starts_with("test_");
        let is_method = self.names.scopes[outer as usize].kind == ScopeKind::Class;
        let untyped = self.read_signature(name, open..close, outline.end, is_method);
        self.open_block(BlockKind::Function, at);
        self.names.open(ScopeKind::Function);
        if let Some(block) = self.blocks.last_mut() {
            block.outer_scope = outer;
            block.is_async = keyword > at;
            block.around.is_test |= is_test;
            block.untyped = untyped;
            block.size = Some(Size {
                name,
                lines_before: self.lines,
                inner_lines: 0,
            });
        }
        self.bind_parameters(first_parameter);
        let is_registered = std::mem::take(&mut self.is_registered);
        if !is_registered {
            self.check_parameters(name, open, close);
        }
    }

    fn define(&mut self, name: usize, is_overload: bool) {
        let code = self.code(name);
        self.names
            .bind(code, name, BindingKind::Definition, self.block_id());
        if let Some(binding) = self.names.bindings.last_mut() {
            binding.is_overload = is_overload;
        }
    }

    fn bind_parameters(&mut self, first: usize) {
        for index in first..self.parameter_tokens.len() {
            let token = self.parameter_tokens[index];
            self.names
                .bind(self.code(token), token, BindingKind::Parameter, 0);
        }
        self.parameter_tokens.truncate(first);
    }

    pub(super) fn type_parameters(&mut self, open: usize) -> usize {
        let close = self.brackets.close_of(open);
        self.names.open(ScopeKind::TypeParameters);
        let first = self.parameter_tokens.len();
        self.parameters(open + 1, close);
        self.bind_parameters(first);
        close + 1
    }

    fn parameters(&mut self, from: usize, close: usize) {
        let mut at = from;
        while at < close {
            if !self.code(at).is_python_name() {
                at += 1;
                continue;
            }
            self.parameter_tokens.push(at);
            at += 1;
            let annotation = at + 1;
            if self.code(at).is(b':') {
                let end = self.end_of_part(at + 1, close, b",=");
                self.walk(at + 1, end, Mode::Annotation);
                self.check_unions(at + 1, end);
                at = end;
            }
            if self.code(at).is(b'=') {
                let end = self.end_of_part(at + 1, close, b",");
                if !self.is_stub && !self.is_read_only_type(annotation, at) {
                    self.check_default(at + 1, end);
                }
                self.walk(at + 1, end, Mode::Load);
                at = end;
            }
        }
    }

    /// The arguments of the call that opens here.
    pub(super) fn parts_of_call(&self, open: usize) -> Vec<Range<usize>> {
        let close = self.brackets.close_of(open);
        let mut arguments = Vec::new();
        let mut at = open + 1;
        while at < close {
            let end = self.end_of_part(at, close, b",");
            if end > at {
                arguments.push(at..end);
            }
            at = end + 1;
        }
        arguments
    }

    pub(super) fn end_of_part(&self, from: usize, end: usize, stops: &[u8]) -> usize {
        let mut at = from;
        let mut lambdas = 0usize;
        while at < end {
            let code = self.code(at);
            if code.opens() {
                at = self.brackets.close_of(at);
            } else if code == word::LAMBDA {
                lambdas += 1;
            } else if code.is(b':') {
                lambdas = lambdas.saturating_sub(1);
            } else if lambdas == 0 && code.is_any(stops) {
                return at;
            }
            at += 1;
        }
        end
    }

    pub(super) fn class(&mut self, at: usize, outline: &Outline) {
        let name = at + 1;
        self.is_registered = false;
        self.cache = None;
        let is_enum = (name + 1..outline.end).any(|index| {
            let base = self.text(index);
            base.ends_with("Enum") || base.ends_with("Flag")
        });
        let outer = self.names.current;
        let mut bases = name + 1;
        if self.code(bases).is(b'[') {
            bases = self.type_parameters(bases);
        }
        self.walk(bases, outline.end, Mode::Load);
        let enclosing = std::mem::replace(&mut self.names.current, outer);
        self.define(name, false);
        self.names.current = enclosing;
        self.open_block(BlockKind::Class, at);
        self.names.open(ScopeKind::Class);
        if let Some(block) = self.blocks.last_mut() {
            block.is_enum = is_enum;
            block.outer_scope = outer;
        }
    }

    pub(super) fn case(&mut self, at: usize, outline: &Outline) -> usize {
        let end = outline.colon.unwrap_or(outline.end);
        let mut guard = at + 1;
        while guard < end && self.code(guard) != word::IF {
            guard = if self.code(guard).opens() {
                self.brackets.close_of(guard) + 1
            } else {
                guard + 1
            };
        }
        for index in at + 1..guard {
            self.pattern_name(index);
        }
        self.walk(guard + 1, end, Mode::Load);
        self.open_block(BlockKind::Branch, at);
        outline.next.min(end + 1)
    }

    fn pattern_name(&mut self, index: usize) {
        let code = self.code(index);
        let next = self.code(index + 1);
        if !code.is_python_name() || code == word::UNDERSCORE || self.code(index - 1).is(b'.') {
            return;
        }
        if next.is_any(b".(") {
            let offset = self.tokens[index].start();
            self.names.refer(code, offset, Use::Code, false);
        } else if !next.is(b'=') {
            self.names
                .bind(code, index, BindingKind::Other, self.block_id());
        }
    }
}
