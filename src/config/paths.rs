use ignore::gitignore::Gitignore;
use xfmt_format::Style;
use xfmt_lint::Limits;

/// The settings that can differ from path to path.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PathSettings {
    /// Whether xfmt may write the file. Without that, it only lints.
    pub(crate) formats: bool,
    pub(crate) style: Style,
    pub(crate) limits: Limits,
    pub(crate) pins_by_hash: bool,
    pub(crate) requires_types: bool,
}

impl Default for PathSettings {
    fn default() -> Self {
        Self {
            formats: true,
            style: Style::default(),
            limits: Limits::default(),
            pins_by_hash: false,
            requires_types: false,
        }
    }
}

/// What an `xfmt.toml` says about them, for all files or for some.
#[derive(Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub(crate) formats: Option<bool>,
    pub(crate) indent_width: Option<usize>,
    pub(crate) line_width: Option<usize>,
    pub(crate) file_lines: Option<usize>,
    pub(crate) component_lines: Option<usize>,
    pub(crate) nesting: Option<usize>,
    pub(crate) function_lines: Option<usize>,
    pub(crate) parameters: Option<usize>,
}

impl Changes {
    pub(crate) fn apply(&self, settings: &mut PathSettings) {
        let PathSettings {
            formats,
            style,
            limits,
            ..
        } = settings;
        *formats = self.formats.unwrap_or(*formats);
        limits.component_lines = self.component_lines.or(limits.component_lines);
        style.indent_width = self.indent_width.or(style.indent_width);
        for (change, setting) in [
            (self.line_width, &mut style.line_width),
            (self.line_width, &mut limits.line_width),
            (self.file_lines, &mut limits.file_lines),
            (self.nesting, &mut limits.nesting),
            (self.function_lines, &mut limits.function_lines),
            (self.parameters, &mut limits.parameters),
        ] {
            *setting = change.unwrap_or(*setting);
        }
    }
}

pub(crate) struct Override {
    pub(crate) paths: Gitignore,
    pub(crate) changes: Changes,
}
