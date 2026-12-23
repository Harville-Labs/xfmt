use crate::code::Code;

/// A bracket that is still open.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bracket {
    pub(super) code: Code,
    pub(super) at: usize,
    pub(super) commas: usize,
    pub(super) angles: usize,
    pub(super) holds_parameters: bool,
    pub(super) opens_function: bool,
    pub(super) is_implementation: bool,
    /// Whether it opens an attribute such as `#[test]`.
    pub(super) is_attribute: bool,
    pub(super) is_test: bool,
    /// Whether the lines inside are statements, and not the parts of one value.
    pub(super) holds_statements: bool,
}

/// The start of a function whose body may follow.
#[derive(Debug, Clone, Copy)]
pub(super) struct Header {
    pub(super) name: usize,
    pub(super) depth: usize,
    pub(super) is_named: bool,
    pub(super) is_inherited: bool,
    pub(super) parameters: Option<usize>,
    pub(super) phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    AfterParameters,
    Initializers,
    Type,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Function {
    pub(super) name: usize,
    pub(super) first_line: usize,
    /// Lines of the functions inside this one that have names of their own.
    pub(super) inner_lines: usize,
    pub(super) is_reported: bool,
}
