use std::ops::Range;

use crate::code::word;

use super::Analysis;

/// An import declaration at the top of a module, by its tokens.
#[derive(Debug, Clone, Copy)]
pub(super) struct Import {
    pub(super) first: usize,
    /// The token after the declaration and its semicolon.
    pub(super) end: usize,
    pub(super) is_type: bool,
    pub(super) default: Option<usize>,
    /// The name after `* as`.
    pub(super) namespace: Option<usize>,
    pub(super) braces: Option<(usize, usize)>,
    pub(super) source: usize,
    pub(super) has_attributes: bool,
}

/// A name between the braces of an import, by its first and last token.
#[derive(Debug, Clone, Copy)]
pub(super) struct Specifier {
    pub(super) first: usize,
    pub(super) last: usize,
}

impl Import {
    pub(super) fn is_bare(&self) -> bool {
        self.default.is_none() && self.namespace.is_none() && self.braces.is_none()
    }
}

impl Analysis<'_> {
    /// Reads the import that starts at a token, or returns `None` for a form it doesn't know.
    pub(super) fn read_import(&self, first: usize) -> Option<Import> {
        let mut at = first + 1;
        let names_a_type = self.code(at) == word::TYPE
            && (self.code(at + 1).is_any(b"{*")
                || (self.code(at + 1).is_word()
                    && !(self.code(at + 1) == word::FROM && self.code(at + 2).is_string())));
        at += usize::from(names_a_type);
        let mut import = Import {
            first,
            end: first,
            is_type: names_a_type,
            default: None,
            namespace: None,
            braces: None,
            source: at,
            has_attributes: false,
        };
        if !self.code(at).is_string() {
            if self.code(at).is_word() {
                import.default = Some(at);
                at += 1;
                if self.code(at).is(b',') {
                    at += 1;
                } else if self.code(at) != word::FROM {
                    return None;
                }
            }
            if self.code(at).is(b'*') && self.code(at + 1) == word::AS {
                import.namespace = Some(at + 2);
                at += 3;
            } else if self.code(at).is(b'{') {
                let close = self.close_of(at)?;
                import.braces = Some((at, close));
                at = close + 1;
            }
            if self.code(at) != word::FROM || !self.code(at + 1).is_string() {
                return None;
            }
            import.source = at + 1;
        }
        at = import.source + 1;
        if matches!(self.text(at), "with" | "assert") && self.code(at + 1).is(b'{') {
            import.has_attributes = true;
            at = self.close_of(at + 1)? + 1;
        }
        let has_semicolon = self.code(at).is(b';');
        import.end = at + usize::from(has_semicolon);
        let is_whole = has_semicolon || at == self.tokens.len() || self.starts_line(at);
        is_whole.then_some(import)
    }

    pub(super) fn specifiers(&self, import: &Import) -> Vec<Specifier> {
        let Some((open, close)) = import.braces else {
            return Vec::new();
        };
        let mut specifiers = Vec::new();
        let mut first = open + 1;
        for at in open + 1..=close {
            if at == close || self.code(at).is(b',') {
                if at > first {
                    specifiers.push(Specifier {
                        first,
                        last: at - 1,
                    });
                }
                first = at + 1;
            }
        }
        specifiers
    }

    pub(super) fn specifier_range(&self, specifier: Specifier) -> Range<usize> {
        self.tokens[specifier.first].start()..self.tokens[specifier.last].end()
    }

    pub(super) fn import_range(&self, import: &Import) -> Range<usize> {
        self.tokens[import.first].start()..self.tokens[import.end - 1].end()
    }

    /// Whether the declaration has its lines to itself, apart from comments.
    pub(super) fn has_own_lines(&self, import: &Import) -> bool {
        self.starts_line(import.first)
            && (import.end == self.tokens.len() || self.starts_line(import.end))
    }
}
