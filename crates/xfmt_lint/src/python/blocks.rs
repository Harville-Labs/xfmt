use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockKind {
    Module,
    Function,
    Class,
    Branch,
    Loop,
    Try,
    Except,
    Finally,
    With,
    Match,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Guarded {
    pub(super) bindings: Range<usize>,
    pub(super) references: Range<usize>,
}

#[derive(Debug, Clone)]
pub(super) struct Block {
    pub(super) kind: BlockKind,
    pub(super) header_indent: usize,
    pub(super) id: u32,
    pub(super) depth: usize,
    pub(super) outer_scope: u32,
    pub(super) is_async: bool,
    pub(super) finally_return: bool,
    pub(super) finally_jump: bool,
    pub(super) end: Ending,
    pub(super) guarded: Guarded,
    pub(super) handler: Option<Handler>,
    pub(super) silences_imports: bool,
    pub(super) looping: Looping,
    /// Where the block takes something out of what the loop around it goes over.
    pub(super) mutation: Option<usize>,
    /// Where a function starts, for its length.
    pub(super) size: Option<Size>,
}

/// The tokens of the innermost loop around a block. Empty ranges mean that there is none.
#[derive(Debug, Clone, Default)]
pub(super) struct Looping {
    pub(super) targets: Range<usize>,
    pub(super) iterated: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    Open,
    Left,
    DeadCode { offset: usize, yields: usize },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Handler {
    pub(super) code: crate::code::Code,
    pub(super) token: usize,
    pub(super) references_before: u32,
}

/// How much of a function has been read.
#[derive(Debug, Clone, Copy)]
pub(super) struct Size {
    pub(super) name: usize,
    pub(super) lines_before: usize,
    /// Lines of the functions and classes inside this one.
    pub(super) inner_lines: usize,
}

impl Block {
    pub(super) fn module() -> Self {
        Self {
            kind: BlockKind::Module,
            header_indent: 0,
            id: 0,
            depth: 0,
            outer_scope: 0,
            is_async: false,
            finally_return: false,
            finally_jump: false,
            end: Ending::Open,
            guarded: Guarded::default(),
            handler: None,
            silences_imports: false,
            looping: Looping::default(),
            mutation: None,
            size: None,
        }
    }

    pub(super) fn child(&self, kind: BlockKind, header_indent: usize, id: u32) -> Self {
        let starts_function = matches!(kind, BlockKind::Function | BlockKind::Class);
        Self {
            kind,
            header_indent,
            id,
            depth: if starts_function { 0 } else { self.depth },
            outer_scope: 0,
            is_async: !starts_function && self.is_async,
            finally_return: !starts_function && (self.finally_return || kind == BlockKind::Finally),
            finally_jump: !starts_function
                && kind != BlockKind::Loop
                && (self.finally_jump || kind == BlockKind::Finally),
            looping: if starts_function {
                Looping::default()
            } else {
                self.looping.clone()
            },
            ..Self::module()
        }
    }
}
