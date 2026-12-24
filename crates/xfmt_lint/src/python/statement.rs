use crate::{
    Finding, Rule,
    code::{Code, word},
    nesting,
};

use super::{
    Analysis,
    blocks::{BlockKind, Ending, Guarded, Handler},
    expression::Mode,
    handlers::Caught,
    names::{BindingKind, Use},
    outline::Outline,
};

const UNREACHABLE: &str = "This code never runs, because the line before it always leaves the block. Delete it or move it up.";
const HANDLER: &str = "is caught but never used. Drop the `as` part, or use the error.";
const FINALLY: &str = "Leaving a `finally` block this way discards any error being raised. Move this statement after the `finally`.";

impl Analysis<'_> {
    pub(super) fn statement(&mut self, at: usize, outline: &Outline) -> usize {
        self.note_dead_code(at);
        let end = outline.end;
        let code = self.code(at);
        let was_overload = std::mem::take(&mut self.is_overload);
        match code {
            word::IMPORT | word::FROM => self.import_statement(at, outline),
            word::DEF => self.function(at, at, outline, was_overload),
            word::CLASS => self.class(at, outline),
            word::ASYNC => match self.code(at + 1) {
                word::DEF => self.function(at, at + 1, outline, was_overload),
                word::FOR => self.for_loop(at, at + 1, end),
                _ => self.with(at, at + 1, end),
            },
            word::FOR => self.for_loop(at, at, end),
            word::WITH => self.with(at, at, end),
            word::WHILE => self.branch(BlockKind::Loop, at, outline),
            word::IF => self.branch(BlockKind::Branch, at, outline),
            word::ELIF | word::ELSE => {
                self.open_block(BlockKind::Branch, at);
                self.check_tuple_condition(at, end);
                if code == word::ELIF {
                    self.check_condition(at, outline);
                }
                self.walk(at + 1, end, Mode::Load);
            }
            word::TRY => {
                self.open_block(BlockKind::Try, at);
                self.count_nesting(at);
                self.start_guarding();
            }
            word::EXCEPT => self.except(at, outline),
            word::FINALLY => self.open_block(BlockKind::Finally, at),
            word::GLOBAL => self.outer_names(at, end, true),
            word::NONLOCAL => self.outer_names(at, end, false),
            word::RETURN | word::RAISE | word::BREAK | word::CONTINUE => self.leave(at, code, end),
            word::ASSERT => {
                self.check_tuple_condition(at, end);
                self.check_assert(at, end);
                self.walk(at + 1, end, Mode::Load);
            }
            word::DEL => {
                self.note_mutation(at, end);
                self.walk(at + 1, end, Mode::Load);
            }
            _ if code.is(b'@') => {
                self.is_overload =
                    was_overload || (at..end).any(|index| self.text(index).ends_with("overload"));
                self.note_cache(at, end);
                self.is_registered |= (at..end).any(|index| self.code(index).is_any(b".("));
                self.walk(at + 1, end, Mode::Load);
            }
            word::MATCH if self.starts_match(at, outline) => {
                self.open_block(BlockKind::Match, at);
                self.count_nesting(at);
                self.walk(at + 1, end - 1, Mode::Load);
            }
            word::CASE if self.block().kind == BlockKind::Match => return self.case(at, outline),
            word::TYPE if self.code(at + 1).is_python_name() => self.type_alias(at, end),
            _ => self.simple(at, outline),
        }
        outline.next
    }

    fn note_dead_code(&mut self, at: usize) {
        let offset = self.tokens[at].start();
        let yields = self.yields;
        if let Some(block) = self.blocks.last_mut()
            && block.end == Ending::Left
            && !self.tokens[at].code().is_string()
        {
            block.end = Ending::DeadCode { offset, yields };
        }
    }

    pub(super) fn close_blocks(&mut self, indent: usize) {
        while self.blocks.len() > 1 && self.block().header_indent >= indent {
            let Some(block) = self.blocks.pop() else {
                return;
            };
            self.report_dead_code(block.end);
            if let Some(mutation) = block.mutation {
                self.leave_mutation(block.kind, mutation);
            }
            if matches!(block.kind, BlockKind::Function | BlockKind::Class) {
                self.names.current = block.outer_scope;
            }
            if let Some(size) = block.size {
                self.check_length(size);
            }
            if let Some(untyped) = &block.untyped {
                self.check_signature(untyped);
            }
            if let Some(except) = block.except {
                self.check_broad_catch(except, &block.caught);
            }
            if let Some(handler) = block.handler {
                self.close_handler(handler);
            }
            let mut guarded = block.guarded;
            if block.kind == BlockKind::Try {
                guarded.bindings.end = self.names.bindings.len();
                guarded.references.end = self.names.references.len();
            }
            if block.silences_imports {
                self.guard_imports(guarded.bindings.start..self.names.bindings.len());
            }
            self.follows_handler = block.kind == BlockKind::Except;
            self.closed_try =
                matches!(block.kind, BlockKind::Try | BlockKind::Except).then_some(guarded);
        }
    }

    pub(super) fn close_module(&mut self) {
        let end = self.block().end;
        self.report_dead_code(end);
    }

    fn report_dead_code(&mut self, end: Ending) {
        if let Ending::DeadCode { offset, yields } = end
            && yields == self.yields
        {
            self.findings
                .push(Finding::new(Rule::Unreachable, offset, UNREACHABLE));
        }
    }

    fn close_handler(&mut self, handler: Handler) {
        let is_used = self.names.reference_count(handler.code) != handler.references_before;
        let name = self.text(handler.token);
        if !is_used && !name.starts_with('_') && !self.names.scope().shows_locals {
            let message = format!("`{}` {HANDLER}", self.text(handler.token));
            self.report(Rule::UnusedVariable, handler.token, message);
        }
    }

    fn start_guarding(&mut self) {
        let guarded = Guarded {
            bindings: self.names.bindings.len()..self.names.bindings.len(),
            references: self.names.references.len()..self.names.references.len(),
        };
        if let Some(block) = self.blocks.last_mut() {
            block.guarded = guarded;
        }
    }

    fn guard_imports(&mut self, range: std::ops::Range<usize>) {
        for binding in &mut self.names.bindings[range] {
            binding.is_guarded = true;
        }
    }

    pub(super) fn count_nesting(&mut self, at: usize) {
        let offset = self.tokens[at].start();
        if let Some(block) = self.blocks.last_mut() {
            block.depth += 1;
            nesting::report(block.depth, self.limits.nesting, offset, self.findings);
        }
    }

    fn branch(&mut self, kind: BlockKind, at: usize, outline: &Outline) {
        let end = outline.end;
        self.open_block(kind, at);
        if kind == BlockKind::Loop && self.is_endless_loop(at, end) {
            self.serve();
        }
        self.count_nesting(at);
        self.check_tuple_condition(at, end);
        self.check_condition(at, outline);
        self.walk(at + 1, end, Mode::Load);
    }

    fn for_loop(&mut self, at: usize, keyword: usize, end: usize) {
        self.open_block(BlockKind::Loop, at);
        self.count_nesting(at);
        let mut target_end = keyword + 1;
        while target_end < end && self.code(target_end) != word::IN {
            target_end = if self.code(target_end).opens() {
                self.brackets.close_of(target_end) + 1
            } else {
                target_end + 1
            };
        }
        self.enter_loop(keyword + 1..target_end, target_end + 1..end);
        self.walk(keyword + 1, target_end, Mode::Store(BindingKind::Loop));
        self.walk(target_end + 1, end, Mode::Load);
    }

    fn with(&mut self, at: usize, keyword: usize, end: usize) {
        self.open_block(BlockKind::With, at);
        self.count_nesting(at);
        self.start_guarding();
        let mentions = |wanted: Code| (keyword..end).any(|index| self.code(index) == wanted);
        let silences_imports = mentions(word::SUPPRESS);
        if let Some(block) = self.blocks.last_mut() {
            block.silences_imports = silences_imports;
        }
        self.walk(keyword + 1, end, Mode::Load);
    }

    fn except(&mut self, at: usize, outline: &Outline) {
        self.check_rethrown(at, outline);
        let types_end = outline.alias.unwrap_or(outline.end);
        let mut guarded = self.closed_try.take().unwrap_or_default();
        self.open_block(BlockKind::Except, at);
        let catches = |wanted: &[Code]| {
            at + 1 == types_end || (at..types_end).any(|index| wanted.contains(&self.code(index)))
        };
        let any = [word::EXCEPTION, word::BASE_EXCEPTION];
        let catches_import =
            catches(&any) || catches(&[word::IMPORT_ERROR, word::MODULE_NOT_FOUND_ERROR]);
        let catches_name = catches(&any) || catches(&[word::NAME_ERROR]);
        if catches_import {
            self.guard_imports(std::mem::take(&mut guarded.bindings));
        }
        if catches_name {
            for reference in &mut self.names.references[std::mem::take(&mut guarded.references)] {
                reference.is_guarded = true;
            }
        }
        self.walk(at + 1, types_end, Mode::Load);
        let mut handler = None;
        if let Some(alias) = outline.alias
            && self.code(alias + 1).is_python_name()
        {
            let code = self.code(alias + 1);
            handler = Some(Handler {
                code,
                token: alias + 1,
                references_before: self.names.reference_count(code),
            });
            self.names
                .bind(code, alias + 1, BindingKind::Other, self.block_id());
        }
        let caught = Caught {
            is_broad: self.is_broad(at, types_end),
            ..Caught::default()
        };
        if let Some(block) = self.blocks.last_mut() {
            (block.guarded, block.handler) = (guarded, handler);
            (block.except, block.caught) = (Some(at), caught);
        }
    }

    fn outer_names(&mut self, at: usize, end: usize, is_global: bool) {
        for index in at + 1..end {
            let code = self.code(index);
            if !code.is_python_name() {
                continue;
            }
            let offset = self.tokens[index].start();
            self.names.bind(code, index, BindingKind::Other, 0);
            if is_global {
                self.names.bind_in(0, code, index, BindingKind::Other, 0);
                self.names.use_in_module(code, offset);
            } else {
                self.names.use_in_enclosing_scope(code, offset);
            }
        }
    }

    fn leave(&mut self, at: usize, code: Code, end: usize) {
        let block = self.block();
        let discards = match code {
            word::RETURN => block.finally_return,
            word::BREAK | word::CONTINUE => block.finally_jump,
            _ => false,
        };
        if discards {
            self.report(Rule::FinallyExit, at, FINALLY);
        }
        if code == word::RAISE && self.code(at + 1) == word::NOT_IMPLEMENTED {
            self.report(
                Rule::RaiseNotImplemented,
                at,
                "`NotImplemented` is not an exception. Raise `NotImplementedError` instead.",
            );
        }
        if code == word::RAISE {
            self.check_raised_text(at, end);
            self.check_cause(at, end);
            self.pass_error_on();
        } else if self.returns_value(at, end) {
            self.note_returned_value();
        }
        self.walk(at + 1, end, Mode::Load);
        if let Some(block) = self.blocks.last_mut()
            && code != word::CONTINUE
        {
            block.mutation = None;
        }
        if let Some(block) = self.blocks.last_mut()
            && block.end == Ending::Open
        {
            block.end = Ending::Left;
        }
    }

    fn starts_match(&self, at: usize, outline: &Outline) -> bool {
        outline.colon.is_some_and(|colon| {
            colon > at + 1 && colon + 1 == outline.end && outline.next == outline.end
        })
    }

    fn type_alias(&mut self, at: usize, end: usize) {
        self.names
            .bind(self.code(at + 1), at + 1, BindingKind::Other, 0);
        let outer = self.names.current;
        let mut value = at + 2;
        if self.code(value).is(b'[') {
            value = self.type_parameters(value);
        }
        self.walk(value + 1, end, Mode::Annotation);
        self.names.current = outer;
    }

    fn simple(&mut self, at: usize, outline: &Outline) {
        let end = outline.end;
        let is_exports = self.code(at) == word::DUNDER_ALL && self.names.is_at_module_level();
        if is_exports {
            self.exports(at, end);
        }
        if let Some(update) = outline.update {
            self.walk(at, update, Mode::Load);
            if self.code(at).is_python_name() && update == at + 1 {
                self.names
                    .bind(self.code(at), at, BindingKind::Other, self.block_id());
            }
            self.walk(update + 1, end, Mode::Load);
        } else if let Some(colon) = outline.colon {
            self.annotated(at, colon, outline);
        } else if let Some(assignment) = outline.assignment {
            let is_tuple = outline.comma.is_some_and(|comma| comma < assignment);
            let kind = if is_tuple {
                BindingKind::Unpacked
            } else {
                BindingKind::Assignment
            };
            self.check_self_assignment(at, end);
            self.walk(at, assignment, Mode::Store(kind));
            self.walk(assignment + 1, end, Mode::Load);
        } else {
            self.check_useless(at, outline);
            self.note_mutation(at, end);
            self.walk(at, end, Mode::Load);
        }
    }

    fn annotated(&mut self, at: usize, colon: usize, outline: &Outline) {
        let value = outline.assignment.unwrap_or(outline.end);
        let kind = if outline.assignment.is_some() {
            BindingKind::Assignment
        } else {
            BindingKind::Annotation
        };
        self.walk(at, colon, Mode::Store(kind));
        self.walk(colon + 1, value, Mode::Annotation);
        self.check_unions(colon + 1, value);
        if value < outline.end {
            let is_alias = (colon..value).any(|index| self.code(index) == word::TYPE_ALIAS);
            let mode = if is_alias {
                Mode::Annotation
            } else {
                Mode::Load
            };
            self.walk(value + 1, outline.end, mode);
        }
    }

    fn exports(&mut self, at: usize, end: usize) {
        for index in at + 1..end {
            let code = self.code(index);
            if code == Code::STRING {
                let token = self.tokens[index];
                let text = token.text(self.source);
                let name = text
                    .get(1..text.len().saturating_sub(1))
                    .unwrap_or_default();
                let code = self.interner.intern(name);
                self.names.refer(code, token.start(), Use::Export, false);
            } else if index > at + 2 && (code.is_word() || code.is(b'*')) {
                self.has_open_exports = true;
            }
        }
    }
}
