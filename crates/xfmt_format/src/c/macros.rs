use super::{
    line::column,
    parse::Parser,
    token::{Kind, Role},
};

const MIN_MACRO_NAME: usize = 5;

impl Parser<'_> {
    /// Ends a line that holds only a macro, which needs no semicolon.
    pub fn end_macro(&mut self, at: usize) {
        let first = self.draft.first as usize;
        let name = (first..=at).find(|&index| !self.tokens[index].is_comment());
        let name = name.unwrap_or(first);
        let is_call = self.tokens[at].kind == Kind::CloseParen;
        let is_alone = if is_call {
            self.tokens[at].mate as usize == name + 1
        } else {
            name == at && self.tokens[at + 1].kind != Kind::OpenParen
        };
        let mut after = at + 1;
        while self.tokens[after].is_comment() && self.tokens[after].newlines == 0 {
            after += 1;
        }
        let next = self.tokens[after];
        let text = self.tokens[name].text(self.source);
        if is_call && self.ends_definition(first, at) {
            self.end_line(at);
            self.complete();
            return;
        }
        let is_macro = is_alone
            && !self.draft.continues
            && self.tokens[name].kind == Kind::Name
            && next.newlines > 0
            && (text.len() >= MIN_MACRO_NAME && is_upper(text) || is_call && names_macro(text))
            && starts_line(next.kind)
            && !(next.kind == Kind::Star && self.declares());
        if is_macro {
            self.tokens[name].role = Role::Macro;
            self.end_line(at);
            self.complete();
        }
    }

    /// Whether a macro call at `at` ends a definition, as in `ITEMS(x) = {...} ITEMS_END(x)`.
    fn ends_definition(&self, first: usize, at: usize) -> bool {
        let next = &self.tokens[at + 1];
        let open = self.tokens[at].mate as usize;
        if next.newlines == 0 || !self.declares() || open < first + 2 {
            return false;
        }
        let (name, before) = (&self.tokens[open - 1], &self.tokens[open - 2]);
        let is_call = name.kind == Kind::Name && names_macro(name.text(self.source));
        let is_start = matches!(
            next.kind,
            Kind::Name | Kind::Static | Kind::Struct | Kind::Extern | Kind::Typedef | Kind::Type
        ) || next.is_comment();
        is_call
            && is_start
            && matches!(before.kind, Kind::CloseBrace | Kind::CloseParen)
            && (column(self.source, next) == column(self.source, &self.tokens[first])
                || self.describes_directive(at + 1))
    }

    /// Whether the comment at `at` lines up with a directive below it.
    fn describes_directive(&self, at: usize) -> bool {
        let below = self.tokens[at..].iter().find(|token| !token.is_comment());
        let own = column(self.source, &self.tokens[at]);
        self.tokens[at].is_comment()
            && below.is_some_and(|below| below.is_directive() && column(self.source, below) == own)
    }
}

pub(super) fn is_upper(text: &[u8]) -> bool {
    !text.iter().any(u8::is_ascii_lowercase)
}

/// Whether a name starts with capitals, as in `DEFINE_ITEMS_const`.
fn names_macro(text: &[u8]) -> bool {
    let capitals = text
        .iter()
        .take_while(|byte| !byte.is_ascii_lowercase())
        .count();
    capitals == text.len() || capitals > 2
}

fn starts_line(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::Semicolon
            | Kind::OpenBrace
            | Kind::Dot
            | Kind::Arrow
            | Kind::PointerToMember
            | Kind::Less
            | Kind::Greater
            | Kind::Slash
            | Kind::Percent
            | Kind::Plus
            | Kind::Minus
            | Kind::Or
            | Kind::Xor
            | Kind::OrOr
            | Kind::AndAnd
            | Kind::Question
            | Kind::Comma
            | Kind::ShiftLeft
            | Kind::Equal
            | Kind::Assign
            | Kind::Relation
            | Kind::Equality
            | Kind::Colon
            | Kind::Noexcept
            | Kind::CloseParen
    )
}
