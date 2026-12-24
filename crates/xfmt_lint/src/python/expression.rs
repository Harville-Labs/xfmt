use crate::code::{Code, word};

use super::{
    Analysis,
    names::{BindingKind, ScopeKind, Use},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Line,
    Group,
    Call,
    Subscript,
    Brace,
    Placeholder,
    Lambda,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Frame {
    kind: FrameKind,
    store: Option<BindingKind>,
    is_annotation: bool,
    names_types: bool,
    is_comprehension: bool,
    is_parameters: bool,
    has_iterated: bool,
    skips_own_scope: bool,
    expects_key: bool,
    first_key: usize,
    scope: u32,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Mode {
    Load,
    Annotation,
    Store(BindingKind),
}

impl Analysis<'_> {
    pub(super) fn walk(&mut self, from: usize, to: usize, mode: Mode) {
        let mut top = Frame {
            kind: FrameKind::Line,
            store: match mode {
                Mode::Store(kind) => Some(kind),
                _ => None,
            },
            is_annotation: matches!(mode, Mode::Annotation),
            names_types: matches!(mode, Mode::Annotation),
            is_comprehension: false,
            is_parameters: false,
            has_iterated: false,
            skips_own_scope: false,
            expects_key: false,
            first_key: 0,
            scope: self.names.current,
        };
        self.frames.clear();
        for index in from..to {
            let code = self.code(index);
            if code.is_word() {
                self.word(index, from, to, code, &mut top);
            } else if code.opens() {
                let inner = self.open_frame(index, from, code, &top);
                self.frames.push(top);
                top = inner;
            } else if code.closes() {
                self.leave_lambdas(&mut top);
                if top.kind == FrameKind::Brace {
                    self.report_duplicate_keys(top.first_key);
                }
                if let Some(outer) = self.frames.pop() {
                    top = outer;
                    self.names.current = top.scope;
                }
            } else if code.is(b',') {
                if !(top.kind == FrameKind::Lambda && top.is_parameters) {
                    self.leave_lambdas(&mut top);
                }
                top.expects_key = top.kind == FrameKind::Brace;
                if top.store == Some(BindingKind::Resource) {
                    top.store = None;
                }
            } else if code.is(b':') {
                if top.kind == FrameKind::Lambda && top.is_parameters {
                    (top.is_parameters, top.skips_own_scope) = (false, false);
                } else {
                    self.leave_lambdas(&mut top);
                }
            } else if code.is_string() {
                self.string(index, from, &top);
            } else {
                self.check_operator(index, from, to, code);
            }
            if top.expects_key && !code.is(b',') && !code.opens() {
                top.expects_key = false;
                self.note_key(index);
            }
        }
        self.leave_lambdas(&mut top);
        self.names.current = self.frames.first().map_or(top.scope, |line| line.scope);
    }

    fn leave_lambdas(&mut self, top: &mut Frame) {
        while top.kind == FrameKind::Lambda
            && let Some(outer) = self.frames.pop()
        {
            *top = outer;
            self.names.current = top.scope;
        }
    }

    fn open_frame(&mut self, index: usize, from: usize, code: Code, top: &Frame) -> Frame {
        let follows_operand = index > from && self.code(index - 1).ends_python_operand();
        let kind = match code {
            Code::PLACEHOLDER_OPEN => FrameKind::Placeholder,
            _ if code.is(b'{') => FrameKind::Brace,
            _ if code.is(b'(') && follows_operand => FrameKind::Call,
            _ if code.is(b'[') && follows_operand => FrameKind::Subscript,
            _ => FrameKind::Group,
        };
        let callee = if index > from {
            self.code(index - 1)
        } else {
            Code::NONE
        };
        let is_comprehension = self.brackets.holds_comprehension(index);
        if is_comprehension {
            self.names.open(ScopeKind::Comprehension);
        }
        let names_types = match kind {
            FrameKind::Subscript => callee != word::LITERAL,
            FrameKind::Call => matches!(
                callee,
                word::CAST
                    | word::TYPE_VAR
                    | word::NEW_TYPE
                    | word::TYPE_ALIAS_TYPE
                    | word::FORWARD_REF
                    | word::NAMED_TUPLE
                    | word::TYPED_DICT
            ),
            _ => top.names_types,
        };
        Frame {
            kind,
            store: match (kind, top.store) {
                (FrameKind::Group, Some(BindingKind::Assignment | BindingKind::Resource)) => {
                    Some(BindingKind::Unpacked)
                }
                (FrameKind::Group, store) => store,
                _ => None,
            },
            is_annotation: top.is_annotation
                && names_types
                && kind != FrameKind::Call
                && (kind != FrameKind::Subscript || is_generic(callee)),
            names_types,
            is_comprehension,
            is_parameters: false,
            has_iterated: false,
            skips_own_scope: !is_comprehension && top.skips_own_scope,
            expects_key: kind == FrameKind::Brace,
            first_key: self.keys.len(),
            scope: self.names.current,
        }
    }

    fn word(&mut self, index: usize, from: usize, to: usize, code: Code, top: &mut Frame) {
        let follows_dot = index > from && self.code(index - 1).is(b'.');
        if follows_dot && !self.code(index.saturating_sub(2)).is(b'.') {
            self.check_member(index, from, code);
            return;
        }
        if code.is_python_name() {
            self.name(index, from, code, top);
            return;
        }
        match code {
            word::FOR if top.kind == FrameKind::Lambda || top.is_comprehension => {
                if top.kind == FrameKind::Lambda {
                    self.leave_lambdas(top);
                }
                if top.is_comprehension {
                    top.store = Some(BindingKind::Loop);
                    top.skips_own_scope = false;
                }
            }
            word::IN if top.is_comprehension && top.store.is_some() => {
                top.store = None;
                top.skips_own_scope = !top.has_iterated;
                top.has_iterated = true;
            }
            word::IF | word::ASYNC if top.is_comprehension => top.skips_own_scope = false,
            word::AS if top.kind != FrameKind::Lambda => top.store = Some(BindingKind::Resource),
            word::LAMBDA => {
                self.check_loop_closure(index);
                self.frames.push(*top);
                self.names.open(ScopeKind::Lambda);
                *top = Frame {
                    kind: FrameKind::Lambda,
                    store: None,
                    is_annotation: false,
                    names_types: false,
                    is_comprehension: false,
                    is_parameters: true,
                    has_iterated: false,
                    skips_own_scope: true,
                    expects_key: false,
                    first_key: 0,
                    scope: self.names.current,
                };
            }
            word::YIELD => {
                self.yields += 1;
                self.note_returned_value();
            }
            word::IS => self.check_identity(index, from),
            word::NOT => self.check_negation(index),
            word::AND | word::OR => self.check_same_operand(index, from, to),
            _ => {}
        }
    }

    fn name(&mut self, index: usize, from: usize, code: Code, top: &Frame) {
        let next = self.code(index + 1);
        let previous = if index > from {
            self.code(index - 1)
        } else {
            Code::NONE
        };
        if previous.ends_python_operand() {
            self.is_unsure = true;
            return;
        }
        if top.kind == FrameKind::Lambda && top.is_parameters {
            if previous == word::LAMBDA || previous.is_any(b",*") {
                self.names
                    .bind(code, index, BindingKind::Parameter, self.block_id());
                return;
            }
        } else if next.is(b'=') && top.kind != FrameKind::Line {
            return;
        }
        if next == Code::WALRUS {
            let block = self.block_id();
            self.names.bind_outside_comprehension(code, index, block);
            return;
        }
        if let Some(kind) = top.store
            && !next.is_any(b".[(")
        {
            self.names.bind(code, index, kind, self.block_id());
            return;
        }
        let offset = self.tokens[index].start();
        self.names
            .refer(code, offset, Use::Code, top.skips_own_scope);
        if matches!(
            code,
            word::LOCALS | word::VARS | word::EVAL | word::EXEC | word::DIR
        ) {
            self.names.show_locals();
        }
        self.hides_names |= matches!(code, word::GLOBALS | word::EXEC);
        self.reads_names_by_text |= match code {
            word::GLOBALS | word::EXEC | word::EVAL | word::LOCALS => true,
            word::VARS | word::DIR => next.is(b'(') && self.code(index + 2).is(b')'),
            _ => false,
        };
        self.check_call(index, from, code, top.kind == FrameKind::Lambda);
    }

    fn string(&mut self, index: usize, from: usize, top: &Frame) {
        let previous = if index > from {
            self.code(index - 1)
        } else {
            Code::NONE
        };
        if previous.is_string() {
            return;
        }
        if previous.ends_python_operand() && previous != Code::PLACEHOLDER_CLOSE {
            self.is_unsure = true;
            return;
        }
        self.check_format_string(index, from);
        if self.code(index) == Code::STRING && top.names_types {
            self.quoted_type(index, top.is_annotation);
        }
    }

    fn quoted_type(&mut self, index: usize, is_annotation: bool) {
        let token = self.tokens[index];
        let text = token.text(self.source);
        let quotes = |byte: &u8| matches!(byte, b'"' | b'\'');
        let Some(open) = text.iter().position(quotes) else {
            return;
        };
        let inner = text[open..].trim_ascii();
        let start = token.start() + open + inner.iter().take_while(|byte| quotes(byte)).count();
        let is_type = |byte: &u8| {
            byte.is_ascii_alphanumeric()
                || byte.is_ascii_whitespace()
                || matches!(byte, b'_' | b'.' | b',' | b'[' | b']' | b'|')
                || *byte >= 0x80
        };
        let is_plain = self.source[start..token.end()]
            .iter()
            .rev()
            .skip_while(|byte| quotes(byte))
            .all(is_type);
        let usage = if is_annotation && is_plain && !has_adjacent_words(inner) {
            Use::Quoted
        } else {
            Use::Possible
        };
        let mut at = start;
        let end = token.end();
        while at < end {
            let word_length = self.source[at..end]
                .iter()
                .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_' || **byte >= 0x80)
                .count();
            if word_length == 0 {
                at += 1;
                continue;
            }
            let word = &self.source[at..at + word_length];
            let is_name = !word[0].is_ascii_digit() && self.source[at - 1] != b'.';
            let code = self.interner.intern(word);
            if is_name && code.is_python_name() {
                self.names.refer(code, at, usage, false);
            }
            at += word_length;
        }
    }
}

fn is_generic(callee: Code) -> bool {
    callee.is_python_builtin()
        || matches!(
            callee,
            word::OPTIONAL
                | word::UNION
                | word::TYPING_LIST
                | word::TYPING_DICT
                | word::TYPING_TUPLE
                | word::TYPING_TYPE
                | word::ITERABLE
                | word::SEQUENCE
                | word::MAPPING
                | word::COLLECTION
        )
}

fn has_adjacent_words(text: &[u8]) -> bool {
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut last = 0;
    let mut was_spaced = false;
    for &byte in text {
        if byte.is_ascii_whitespace() {
            was_spaced = true;
            continue;
        }
        if was_spaced && is_word(byte) && is_word(last) {
            return true;
        }
        (last, was_spaced) = (byte, false);
    }
    false
}
