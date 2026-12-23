/// How large code may get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Lines in a file.
    pub file_lines: usize,
    /// Levels of nested blocks.
    pub nesting: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file_lines: 500,
            nesting: 4,
        }
    }
}
