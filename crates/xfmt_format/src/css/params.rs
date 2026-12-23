use super::{
    MAX_DEPTH,
    atom::{Atoms, Gap, Role},
    lex::{Kind, Lexer, Token},
    value::Verbatim,
    words,
};

/// What follows the name of an at-rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Params {
    /// `(min-width: 1px) and (color), print`
    Media,
    /// `(display: grid) and (not (color: red))`
    Conditions,
    /// Names, strings or selectors with commas between them.
    List,
    /// Words that only some tool knows, such as the class names of `@apply`.
    Words,
    /// Text that has to stay as it is.
    Exact,
}

impl Params {
    /// Finds the parameters of an at-rule by its name in lowercase.
    pub(super) fn of(name: &[u8], follows_oracle: bool) -> Self {
        let params = match name {
            b"media" | b"custom-media" => Self::Media,
            b"supports" | b"container" | b"import" => Self::Conditions,
            b"layer" | b"scope" | b"custom-variant" | b"custom-selector" | b"nest"
            | b"namespace" | b"plugin" | b"source" | b"config" | b"reference" => Self::List,
            b"charset" => Self::Exact,
            _ => Self::Words,
        };
        let is_tidied = matches!(params, Self::Media | Self::Conditions) && name != b"container";
        if follows_oracle && !is_tidied {
            Self::Exact
        } else {
            params
        }
    }

    /// Reads parameters into atoms.
    pub(super) fn read(self, mut lexer: Lexer, atoms: &mut Atoms) -> Result<(), Verbatim> {
        if self == Self::Exact {
            return Err(Verbatim);
        }
        let source = lexer.source;
        let mut gaps = Gaps::default();
        let mut last = None;
        while let Some(token) = lexer.next() {
            if token.kind == Kind::Comment || gaps.depth > MAX_DEPTH {
                return Err(Verbatim);
            }
            let is_spaced = match self {
                Self::Words | Self::Exact => token.is_spaced,
                _ => gaps.is_spaced(self, last, token, source),
            };
            let gap = if is_spaced && last.is_some() {
                self.gap(last, token, gaps.depth, source)
            } else {
                Gap::None
            };
            let text = token.text(source);
            match token.kind {
                Kind::String if self != Self::Words => {
                    atoms.push_new(Role::Text, gap, |out| words::write_string(text, out));
                }
                _ => atoms.push(Role::Text, gap, token.start, token.end, source),
            }
            last = Some(token);
        }
        Ok(())
    }
}

impl Params {
    /// Returns the space before a token, which can be a place to break a long line.
    fn gap(self, last: Option<Token>, next: Token, depth: usize, source: &[u8]) -> Gap {
        let follows_comma = last.is_some_and(|last| last.kind == Kind::Comma);
        let is_outside = depth == 0 || (depth == 1 && next.kind == Kind::Open);
        match self {
            Self::Conditions if is_outside && !matches!(next.text(source), b"and" | b"or") => {
                Gap::Fill
            }
            Self::Media if follows_comma => Gap::Line,
            _ => Gap::Space,
        }
    }
}

/// How far the reader is in `(name: value)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Feature {
    #[default]
    Outside,
    Open,
    Name,
    Colon,
}

#[derive(Default)]
struct Gaps {
    depth: usize,
    /// The depth of `selector(...)`, whose colons and symbols belong to a selector.
    selector_depth: Option<usize>,
    feature: Feature,
}

impl Gaps {
    fn is_spaced(
        &mut self,
        params: Params,
        last: Option<Token>,
        next: Token,
        source: &[u8],
    ) -> bool {
        self.enter(last, next, source);
        let had_colon = self.feature == Feature::Colon;
        let has_features = matches!(params, Params::Media | Params::Conditions);
        let holds_features = has_features && self.selector_depth.is_none();
        self.feature = match (self.feature, next.kind) {
            (_, Kind::Open) if holds_features => Feature::Open,
            (Feature::Open, Kind::Word) => Feature::Name,
            (Feature::Name, Kind::Colon) => Feature::Colon,
            _ => Feature::Outside,
        };
        let Some(last) = last else {
            return false;
        };
        if last.kind == Kind::Open || matches!(next.kind, Kind::Comma | Kind::Close) {
            return false;
        }
        if last.kind == Kind::Comma || had_colon {
            return true;
        }
        let compares = |token: Token| {
            token.kind == Kind::Operator
                && matches!(token.text(source), b"<" | b">" | b"=" | b"<=" | b">=")
        };
        let has_comparison = holds_features && self.depth > 0;
        let joins = last.kind == Kind::Close && next.kind == Kind::Word && self.depth == 0;
        next.is_spaced || joins || has_comparison && (compares(last) || compares(next))
    }

    fn enter(&mut self, last: Option<Token>, next: Token, source: &[u8]) {
        match next.kind {
            Kind::Open => {
                self.depth += 1;
                let is_selector = last.is_some_and(|last| {
                    !next.is_spaced && last.text(source).eq_ignore_ascii_case(b"selector")
                });
                if is_selector && self.selector_depth.is_none() {
                    self.selector_depth = Some(self.depth);
                }
            }
            Kind::Close => {
                if self.selector_depth == Some(self.depth) {
                    self.selector_depth = None;
                }
                self.depth = self.depth.saturating_sub(1);
            }
            _ => {}
        }
    }
}
