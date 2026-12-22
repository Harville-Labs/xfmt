use super::{
    lex::problem,
    line::{Frame, column},
    parse::Parser,
    token::{Kind, Role},
};
use crate::Unformattable;

const MIN_MACRO_NAME: usize = 5;

type Step = Result<(), Unformattable>;

impl Parser<'_> {
    /// Reads the first code token of a line.
    pub fn start(&mut self) -> Step {
        let kind = self.tokens[self.at].kind;
        match kind {
            Kind::CloseBrace => return self.close_block(),
            Kind::OpenBrace => {
                let at = self.take();
                if self.scope().frame == Frame::Block(Role::LambdaBrace, Kind::Requires) {
                    return self.open_brace(at, Role::ListBrace);
                }
                return self.open_block(at, Role::BlockBrace);
            }
            Kind::Semicolon => {
                let at = self.take();
                self.end_line(at);
                self.complete();
                return Ok(());
            }
            Kind::While if self.draft.after_do => {}
            Kind::If | Kind::For | Kind::While | Kind::Switch | Kind::Catch => {
                self.draft.head = kind;
                self.take();
                return Ok(());
            }
            Kind::Do | Kind::Try | Kind::Else => {
                self.draft.head = kind;
                self.draft.header_done = true;
                self.take();
                return self.after_header();
            }
            Kind::Case | Kind::Default | Kind::Access => self.draft.head = kind,
            Kind::Return | Kind::Namespace | Kind::Extern | Kind::Template | Kind::Asm => {
                self.draft.head = kind;
            }
            _ => {}
        }
        self.proceed()
    }

    /// Reads the next token of a line that has already begun.
    pub fn proceed(&mut self) -> Step {
        let kind = self.tokens[self.at].kind;
        if self.is_at_statement() {
            return self.outer_token(kind);
        }
        match kind {
            Kind::OpenParen | Kind::OpenSquare => self.open_bracket(kind),
            Kind::OpenBrace => {
                let at = self.take();
                let role = self.role_in_brackets(at);
                self.open_brace(at, role)
            }
            Kind::CloseParen | Kind::CloseSquare | Kind::CloseBrace => self.close_bracket(kind),
            Kind::Comma | Kind::Semicolon => {
                self.draft.lambda = false;
                self.take();
                Ok(())
            }
            _ => {
                self.take();
                Ok(())
            }
        }
    }

    fn outer_token(&mut self, kind: Kind) -> Step {
        if self.draft.header_done && kind != Kind::OpenBrace {
            self.draft.header_done = false;
        }
        match kind {
            Kind::OpenParen | Kind::OpenSquare => self.open_bracket(kind),
            Kind::OpenBrace => {
                let at = self.take();
                let role = self.role_of_brace(at);
                match role {
                    Role::ListBrace | Role::EnumBrace | Role::LambdaBrace => {
                        self.open_brace(at, role)
                    }
                    _ => self.open_block(at, role),
                }
            }
            Kind::CloseParen | Kind::CloseSquare => {
                let offset = self.tokens[self.at].start as usize;
                Err(problem(offset, "a closing bracket was never opened"))
            }
            Kind::CloseBrace => {
                self.end_line(self.at - 1);
                self.complete();
                self.skip_to_brace()
            }
            Kind::Semicolon => {
                let at = self.take();
                self.end_line(at);
                self.complete();
                Ok(())
            }
            Kind::Colon => self.outer_colon(),
            _ => {
                let at = self.take();
                self.note(at, kind);
                self.end_macro(at);
                Ok(())
            }
        }
    }

    /// `end_line` takes trailing comments, so a brace may no longer be next.
    fn skip_to_brace(&mut self) -> Step {
        if self.tokens[self.at].kind == Kind::CloseBrace {
            self.close_block()
        } else {
            Ok(())
        }
    }

    fn note(&mut self, at: usize, kind: Kind) {
        let before = at.checked_sub(1).map(|before| self.tokens[before].kind);
        let draft = &mut self.draft;
        let is_plain = draft.angles == 0;
        match kind {
            Kind::Less if before == Some(Kind::Template) || draft.angles > 0 => {
                draft.angles += 1;
            }
            Kind::Greater if draft.angles > 0 => draft.angles -= 1,
            Kind::Question => draft.ternaries += 1,
            Kind::Namespace if draft.head == Kind::End => draft.head = kind,
            Kind::Comma => draft.lambda = false,
            Kind::Equal | Kind::Assign if is_plain => {
                draft.assigned = before != Some(Kind::Operator);
            }
            Kind::Struct | Kind::Enum
                if is_plain && !draft.assigned && !draft.called && draft.record != Kind::Enum =>
            {
                draft.record = kind;
            }
            _ => {}
        }
    }

    fn outer_colon(&mut self) -> Step {
        let at = self.take();
        let is_record = matches!(self.scope().frame, Frame::Block(Role::RecordBrace, _));
        let draft = &mut self.draft;
        if draft.ternaries > 0 {
            draft.ternaries -= 1;
            self.tokens[at].role = Role::TernaryColon;
            return Ok(());
        }
        let is_named = draft.count == 2 && self.tokens[at - 1].kind == Kind::Name;
        let ends = match draft.head {
            Kind::Case | Kind::Default => true,
            Kind::Access => draft.count <= 3,
            Kind::End if is_named => {
                draft.head = if is_record { Kind::Access } else { Kind::Goto };
                true
            }
            _ => false,
        };
        if ends {
            self.tokens[at].role = Role::CaseColon;
            let opens = self.tokens[at + 1].kind == Kind::OpenBrace;
            if !opens || draft.head == Kind::Access {
                self.end_line(at);
            }
            return Ok(());
        }
        if draft.called && draft.record == Kind::End && !draft.assigned && !draft.constructor {
            draft.constructor = true;
            self.tokens[at].role = Role::ConstructorColon;
        }
        Ok(())
    }

    fn open_bracket(&mut self, kind: Kind) -> Step {
        let at = self.take();
        if kind == Kind::OpenSquare && self.starts_lambda(at) {
            self.tokens[at].role = Role::LambdaOpen;
            self.draft.lambda = true;
        }
        self.push(Frame::Bracket(kind), at, 0, 0)?;
        self.draft.ternaries = 0;
        if self.tokens[at].role != Role::LambdaOpen {
            self.draft.lambda = false;
        }
        Ok(())
    }

    fn starts_lambda(&self, at: usize) -> bool {
        if at as u32 == self.draft.first {
            return false;
        }
        let before = &self.tokens[at - 1];
        let next = &self.tokens[at + 1];
        let indexes = matches!(
            before.kind,
            Kind::Name
                | Kind::CloseParen
                | Kind::CloseSquare
                | Kind::Greater
                | Kind::Type
                | Kind::Delete
                | Kind::OpenSquare
                | Kind::Star
                | Kind::CloseBrace
                | Kind::Constant
                | Kind::String
                | Kind::Operator
        );
        let follows_or =
            matches!(before.kind, Kind::OpenBrace | Kind::Comma) && self.is_designator(at);
        !indexes && !follows_or && next.kind != Kind::OpenSquare
    }

    /// Whether the bracket holds an array index in a braced list, as in `{[0] = 1}`.
    fn is_designator(&self, at: usize) -> bool {
        let mut depth = 0u32;
        let close = self.tokens[at..].iter().position(|token| {
            match token.kind {
                Kind::OpenSquare => depth += 1,
                Kind::CloseSquare => depth -= 1,
                Kind::End => depth = 0,
                _ => {}
            }
            depth == 0
        });
        let after = close.and_then(|close| self.tokens.get(at + close + 1));
        after.is_some_and(|token| {
            matches!(
                token.kind,
                Kind::Equal | Kind::Dot | Kind::Ellipsis | Kind::OpenSquare
            )
        })
    }

    fn close_bracket(&mut self, kind: Kind) -> Step {
        let at = self.at;
        let expected = match kind {
            Kind::CloseParen => Kind::OpenParen,
            Kind::CloseSquare => Kind::OpenSquare,
            _ => Kind::OpenBrace,
        };
        let scope = *self.scope();
        if scope.frame != Frame::Bracket(expected) {
            let offset = self.tokens[at].start as usize;
            return Err(problem(
                offset,
                "a closing bracket does not match the open one",
            ));
        }
        let open = scope.open as usize;
        self.take();
        self.pop();
        self.tokens[open].mate = at as u32;
        self.tokens[at].mate = open as u32;
        let (first, id) = (self.draft.first, self.draft.id);
        let count = self.draft.count;
        self.draft = scope.draft;
        (self.draft.first, self.draft.id, self.draft.count) = (first, id, count);
        if self.tokens[open].role == Role::LambdaOpen {
            self.tokens[at].role = Role::LambdaClose;
        }
        if self.is_at_statement() && kind == Kind::CloseParen {
            return self.after_outer_parens(open, at);
        }
        Ok(())
    }

    fn after_outer_parens(&mut self, open: usize, at: usize) -> Step {
        let head = self.draft.head;
        let is_control = matches!(
            head,
            Kind::If | Kind::For | Kind::While | Kind::Switch | Kind::Catch
        );
        if is_control && !self.draft.header_done {
            self.draft.header_done = true;
            return self.after_header();
        }
        let before = open.checked_sub(1).map(|before| self.tokens[before]);
        let names_function = before.is_some_and(|before| {
            let is_macro = is_upper(before.text(self.source));
            match before.kind {
                Kind::Name => self.draft.record == Kind::End || !is_macro,
                Kind::CloseParen | Kind::Greater => true,
                _ => self.draft.record == Kind::End && before.kind != Kind::Attribute,
            }
        });
        self.draft.called |= names_function && !self.draft.assigned;
        if self.ends_old_style_parameters(open, at) {
            self.end_line(at);
            return Ok(());
        }
        self.end_macro(at);
        Ok(())
    }

    /// Whether `int f(a, b)` is followed by the declarations of `a` and `b`.
    fn ends_old_style_parameters(&self, open: usize, at: usize) -> bool {
        let is_file_level = matches!(
            self.scope().frame,
            Frame::Root | Frame::Block(Role::NamespaceBrace | Role::ExternBrace, _)
        );
        if open == 0 || !is_file_level || self.draft.count < 5 || self.draft.record != Kind::End {
            return false;
        }
        let names = &self.tokens[open - 1..=at];
        let next = self.tokens[at + 1].kind;
        let after = self
            .tokens
            .get(at + 2)
            .map_or(Kind::End, |token| token.kind);
        names[0].kind == Kind::Name
            && self.draft.first as usize != open - 1
            && names[2..].chunks(2).all(|pair| {
                pair[0].kind == Kind::Name
                    && matches!(
                        pair.get(1).map(|t| t.kind),
                        Some(Kind::Comma | Kind::CloseParen)
                    )
            })
            && matches!(
                next,
                Kind::Type | Kind::Struct | Kind::Name | Kind::Qualifier
            )
            && matches!(after, Kind::Star | Kind::Name | Kind::Type)
    }

    /// Ends a line that holds only a macro, which needs no semicolon.
    fn end_macro(&mut self, at: usize) {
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
            && column(self.source, next) == column(self.source, &self.tokens[first])
    }

    /// Ends the header of `if (...)`, `else`, `do` and the like unless a brace follows.
    fn after_header(&mut self) -> Step {
        let next = self.tokens[self.at].kind;
        let head = self.draft.head;
        if next == Kind::OpenBrace {
            return Ok(());
        }
        if head == Kind::Else && next == Kind::If {
            self.draft.head = Kind::If;
            self.draft.header_done = false;
            self.take();
            return Ok(());
        }
        if next.is_comment() && self.next_code(self.at) == Kind::OpenBrace {
            return Ok(());
        }
        let is_macro = matches!(
            next,
            Kind::Name | Kind::Static | Kind::Attribute | Kind::OpenSquare
        );
        if is_macro && self.brace_follows_annotation() {
            return Ok(());
        }
        let (level, open) = (self.line_level() + 1, self.at - 1);
        self.end_line(open);
        self.push(Frame::Body(head), open, level, level)
    }

    fn brace_follows_annotation(&self) -> bool {
        self.tokens[self.at + 1].kind == Kind::OpenBrace && self.tokens[self.at].kind == Kind::Name
    }

    pub fn line_level(&self) -> u16 {
        let outdent = matches!(
            self.draft.head,
            Kind::Case | Kind::Default | Kind::Access | Kind::Goto
        );
        self.scope().level.saturating_sub(u16::from(outdent))
    }

    /// Closes the headers without braces that the finished statement was the body of.
    pub fn complete(&mut self) {
        while let Frame::Body(head) = self.scope().frame {
            self.pop();
            let next = self.next_code(self.at);
            if head == Kind::If && next == Kind::Else {
                return;
            }
            if head == Kind::Do && next == Kind::While {
                self.draft.after_do = true;
                return;
            }
        }
    }
}

impl Kind {
    pub fn is_comment(self) -> bool {
        matches!(self, Self::LineComment | Self::BlockComment)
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
