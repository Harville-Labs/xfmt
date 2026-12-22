use super::{
    lex::problem,
    line::Frame,
    parse::Parser,
    token::{Kind, Role},
};
use crate::Unformattable;

type Step = Result<(), Unformattable>;

impl Parser<'_> {
    /// Whether a brace opens the body of `requires (...) {`.
    pub fn opens_requirements(&self, at: usize) -> bool {
        let Some(before) = at.checked_sub(1) else {
            return false;
        };
        let token = &self.tokens[before];
        let is_head = |at: usize| self.tokens[at].kind == Kind::Requires;
        let mate = token.mate as usize;
        is_head(before) || token.kind == Kind::CloseParen && mate > 0 && is_head(mate - 1)
    }

    /// Decides what a brace that is not inside other brackets opens.
    pub fn role_of_brace(&self, at: usize) -> Role {
        let draft = &self.draft;
        let before = self.tokens[at - 1].kind;
        if draft.header_done {
            return Role::ControlBrace;
        }
        if before == Kind::String && at >= 2 && self.tokens[at - 2].kind == Kind::Extern {
            return Role::ExternBrace;
        }
        match draft.head {
            Kind::Namespace => return Role::NamespaceBrace,
            Kind::Case | Kind::Default | Kind::Goto if before == Kind::Colon => {
                return Role::BlockBrace;
            }
            Kind::Return => return self.expression_role(at),
            _ => {}
        }
        if draft.lambda || self.opens_requirements(at) {
            return Role::LambdaBrace;
        }
        if draft.assigned || is_operator(before) {
            return Role::ListBrace;
        }
        if draft.record != Kind::End && (!draft.called || before != Kind::CloseParen) {
            let follows_function =
                draft.called && matches!(before, Kind::Qualifier | Kind::Noexcept);
            if !follows_function {
                return match draft.record {
                    Kind::Enum => Role::EnumBrace,
                    _ => Role::RecordBrace,
                };
            }
        }
        if draft.constructor {
            return self.constructor_role(before);
        }
        match before {
            Kind::CloseSquare if !draft.called => Role::ListBrace,
            Kind::Name | Kind::Greater | Kind::Type if !draft.called => self.expression_role(at),
            _ => Role::FunctionBrace,
        }
    }

    /// Tells `Foo() : a{1} {` apart from the body that follows it.
    fn constructor_role(&self, before: Kind) -> Role {
        if matches!(before, Kind::Name | Kind::Greater) {
            Role::ListBrace
        } else {
            Role::FunctionBrace
        }
    }

    pub fn role_in_brackets(&self, at: usize) -> Role {
        if self.draft.lambda || self.opens_requirements(at) {
            return Role::LambdaBrace;
        }
        self.expression_role(at)
    }

    /// Tells a braced list from statements by what comes first inside the braces.
    fn expression_role(&self, at: usize) -> Role {
        if self.draft.lambda {
            return Role::LambdaBrace;
        }
        for token in &self.tokens[at + 1..] {
            match token.kind {
                Kind::Semicolon
                | Kind::If
                | Kind::For
                | Kind::While
                | Kind::Do
                | Kind::Return
                | Kind::Switch
                | Kind::Goto
                | Kind::Break => return Role::LambdaBrace,
                Kind::OpenBrace | Kind::CloseBrace | Kind::End => break,
                _ => {}
            }
        }
        Role::ListBrace
    }

    /// Opens a brace that stays part of the line around it.
    pub fn open_brace(&mut self, at: usize, role: Role) -> Step {
        self.tokens[at].role = role;
        if role == Role::LambdaBrace {
            return self.enter_expression_block(at);
        }
        self.push(Frame::Bracket(Kind::OpenBrace), at, 0, 0)?;
        self.draft.ternaries = 0;
        self.draft.lambda = false;
        Ok(())
    }

    /// Opens a brace that ends its line and holds statements.
    pub fn open_block(&mut self, at: usize, role: Role) -> Step {
        self.tokens[at].role = role;
        let head = self.draft.head;
        let outer = self.line_level();
        let indents = !matches!(role, Role::NamespaceBrace | Role::ExternBrace);
        self.end_line(at);
        self.push(
            Frame::Block(role, head),
            at,
            outer + u16::from(indents),
            outer,
        )
    }

    pub fn close_block(&mut self) -> Step {
        let at = self.at;
        while let Frame::Body(_) = self.scope().frame {
            self.pop();
        }
        let scope = *self.scope();
        let Frame::Block(role, head) = scope.frame else {
            let offset = self.tokens[at].start as usize;
            return Err(problem(offset, "a closing brace was never opened"));
        };
        self.tokens[scope.open as usize].mate = at as u32;
        self.tokens[at].mate = scope.open;
        self.pop();
        if role == Role::LambdaBrace {
            self.draft = scope.draft;
            self.draft.lambda = false;
            self.take();
            self.tokens[at].role = role;
            return Ok(());
        }
        self.draft.after_do = false;
        self.take();
        self.tokens[at].role = role;
        self.draft.count = 0;
        self.after_block(at, role, head, scope.outer_level);
        Ok(())
    }

    fn after_block(&mut self, at: usize, role: Role, head: Kind, level: u16) {
        let next = self.tokens[self.at].kind;
        let next_code = self.next_code(self.at);
        let is_followed = match (role, head) {
            (Role::ControlBrace, Kind::If) => next_code == Kind::Else,
            (Role::ControlBrace, Kind::Do) => next_code == Kind::While,
            (Role::ControlBrace, Kind::Try | Kind::Catch) => next_code == Kind::Catch,
            _ => false,
        };
        if is_followed {
            if next == next_code {
                self.draft.after_do = head == Kind::Do;
            } else {
                self.add_closing_line(at, level);
                self.draft.after_do = head == Kind::Do;
            }
            return;
        }
        let continues = match role {
            Role::RecordBrace => next != Kind::End && !self.tokens[self.at].is_island(),
            Role::BlockBrace => next == Kind::Break && matches!(head, Kind::Case | Kind::Default),
            _ => false,
        };
        if continues {
            self.draft.count = 1;
            if role == Role::BlockBrace {
                self.draft.head = head;
            }
            return;
        }
        let last = if next == Kind::Semicolon { at + 1 } else { at };
        self.add_closing_line(last, level);
        self.complete();
    }

    fn add_closing_line(&mut self, last: usize, level: u16) {
        self.end_line(last);
        if let Some(line) = self.outline.lines.last_mut() {
            line.level = level;
        }
    }
}

fn is_operator(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Equal
            | Kind::Assign
            | Kind::Comma
            | Kind::Question
            | Kind::Colon
            | Kind::Plus
            | Kind::Minus
            | Kind::Slash
            | Kind::Percent
            | Kind::OrOr
            | Kind::Or
            | Kind::Xor
            | Kind::Equality
            | Kind::Relation
            | Kind::Less
            | Kind::ShiftLeft
    )
}
