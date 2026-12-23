/// How large code may get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Lines in a file.
    pub file_lines: usize,
    /// Lines in a component, together with its markup and styles.
    pub component_lines: Option<usize>,
    /// Levels of nested blocks.
    pub nesting: usize,
    /// Lines of code in a function.
    pub function_lines: usize,
    /// Parameters that a call has to put in the right order.
    pub parameters: usize,
    /// Columns in a line that a fix writes.
    pub line_width: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file_lines: 500,
            component_lines: None,
            nesting: 4,
            function_lines: 100,
            parameters: 7,
            line_width: 100,
        }
    }
}
