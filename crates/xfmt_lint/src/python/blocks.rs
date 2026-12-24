use std::ops::Range;

use super::{handlers::Caught, signatures::Untyped};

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
    pub(super) around: Around,
    /// The `except` that opens the block.
    pub(super) except: Option<usize>,
    pub(super) caught: Caught,
    pub(super) is_enum: bool,
    pub(super) untyped: Option<Box<Untyped>>,
}

/// What the lines of a block are inside of, by the place in the list of blocks. A function starts
/// anew, but stays in its test.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Around {
    pub(super) function: Option<usize>,
    pub(super) handler: Option<usize>,
    pub(super) is_test: bool,
    /// Whether a loop around the block runs for as long as the program does.
    pub(super) is_served: bool,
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
            around: Around::default(),
            except: None,
            caught: Caught::default(),
            is_enum: false,
            untyped: None,
        }
    }

    /// A block inside this one, which will be at `index` in the list of blocks.
    pub(super) fn child(
        &self,
        kind: BlockKind,
        header_indent: usize,
        id: u32,
        index: usize,
    ) -> Self {
        let starts_function = matches!(kind, BlockKind::Function | BlockKind::Class);
        let mut around = Around {
            is_test: self.around.is_test,
            ..if starts_function {
                Around::default()
            } else {
                self.around
            }
        };
        match kind {
            BlockKind::Function => around.function = Some(index),
            BlockKind::Except => around.handler = Some(index),
            _ => {}
        }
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
            around,
            ..Self::module()
        }
    }
}
