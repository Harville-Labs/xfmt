use super::{
    roles::{Context, Reader},
    token::{Kind, NONE, Role},
};

impl Reader<'_> {
    pub fn open_paren(&mut self, at: usize, before: Option<usize>) {
        let (kind_before, role_before) = (self.kind(before), self.role(before));
        let depth = self.contexts.len();
        let outer = *self.context();
        let is_top = depth == 1;
        let next = self.kind(self.after(at));
        let mut is_asm = outer.is_asm;
        let kind_before = match kind_before {
            Kind::Greater if role_before != Role::TemplateClose => Kind::Less,
            Kind::CloseParen if role_before == Role::CastClose => Kind::Less,
            kind => kind,
        };
        let (role, is_expression) = match kind_before {
            Kind::If | Kind::While | Kind::Switch => (Role::ControlOpen, true),
            Kind::For | Kind::Catch => (Role::ControlOpen, false),
            Kind::Attribute | Kind::Alignas => (Role::AttributeOpen, true),
            Kind::Typeof => (Role::TypeOpen, true),
            Kind::StaticAssert | Kind::Noexcept | Kind::Sizeof => (Role::CallOpen, true),
            Kind::Asm => {
                is_asm = true;
                (Role::CallOpen, true)
            }
            Kind::Qualifier if is_top && self.is_asm_line() => {
                is_asm = true;
                (Role::CallOpen, true)
            }
            _ if !outer.is_expression
                && matches!(next, Kind::Star | Kind::Xor | Kind::And)
                && self.is_function_type(at) =>
            {
                (Role::FunctionTypeOpen, false)
            }
            Kind::CloseSquare if role_before == Role::LambdaClose => (Role::DeclarationOpen, false),
            Kind::CloseParen if self.opens_as(before, Role::FunctionTypeOpen) => {
                (Role::DeclarationOpen, false)
            }
            Kind::Name
            | Kind::Greater
            | Kind::CloseSquare
            | Kind::Constant
            | Kind::Operator
            | Kind::CloseParen
                if is_top && self.declares && !outer.is_expression =>
            {
                (Role::DeclarationOpen, false)
            }
            Kind::Name | Kind::Greater | Kind::CloseSquare | Kind::Constant | Kind::CloseParen => {
                (Role::CallOpen, outer.is_expression || is_top)
            }
            Kind::OpenParen | Kind::Comma => (Role::Plain, true),
            Kind::End => (Role::Plain, !self.declares),
            _ if matches!(role_before, Role::Binary | Role::CastClose) => (Role::Plain, true),
            _ => (Role::Plain, outer.is_expression),
        };
        if self.tokens[at].role == Role::Plain {
            self.tokens[at].role = role;
        }
        self.contexts.push(Context {
            open: at as u32,
            kind: Kind::OpenParen,
            is_expression,
            is_template: false,
            is_asm,
            ternaries: 0,
        });
    }

    fn is_asm_line(&self) -> bool {
        self.tokens[self.first].kind == Kind::Asm
    }

    fn opens_as(&self, close: Option<usize>, role: Role) -> bool {
        let mate = close.map_or(NONE, |close| self.tokens[close].mate);
        mate != NONE && self.tokens[mate as usize].role == role
    }

    /// Whether `(*name)` is followed by parameters or an array length.
    fn is_function_type(&self, at: usize) -> bool {
        let close = self.tokens[at].mate;
        close != NONE
            && matches!(
                self.kind(self.after(close as usize)),
                Kind::OpenParen | Kind::OpenSquare
            )
    }

    pub fn open_square(&mut self, at: usize, before: Option<usize>) {
        if self.tokens[at].role == Role::Plain {
            let follows_value = matches!(
                self.kind(before),
                Kind::Name | Kind::CloseParen | Kind::CloseSquare | Kind::CloseBrace
            );
            let is_attribute = self.kind(self.after(at)) == Kind::OpenSquare && !follows_value;
            self.tokens[at].role = if is_attribute {
                Role::AttributeOpen
            } else {
                Role::Subscript
            };
        }
        self.push_expression(at, Kind::OpenSquare);
    }

    pub fn open_brace(&mut self, at: usize) {
        if matches!(self.tokens[at].role, Role::ListBrace | Role::EnumBrace) {
            self.push_expression(at, Kind::OpenBrace);
        }
    }

    fn push_expression(&mut self, at: usize, kind: Kind) {
        let is_asm = self.context().is_asm;
        self.contexts.push(Context {
            open: at as u32,
            kind,
            is_expression: true,
            is_template: false,
            is_asm,
            ternaries: 0,
        });
    }

    pub fn close(&mut self, at: usize, before: Option<usize>) {
        let open = self.tokens[at].mate;
        if open == NONE || (open as usize) < self.first {
            return;
        }
        let open = open as usize;
        while self.contexts.len() > 1 {
            let context = self.contexts.pop();
            if context.is_some_and(|context| context.open == open as u32) {
                break;
            }
        }
        if self.tokens[at].kind != Kind::CloseParen {
            if self.tokens[open].role == Role::AttributeOpen {
                self.tokens[at].role = Role::AttributeClose;
            }
            return;
        }
        self.pointers_before(at);
        match self.tokens[open].role {
            Role::AttributeOpen => self.tokens[at].role = Role::AttributeClose,
            Role::Plain if before != Some(open) && self.is_cast(open, at) => {
                self.tokens[at].role = Role::CastClose;
            }
            _ => {}
        }
    }

    fn is_cast(&self, open: usize, close: usize) -> bool {
        let Some(next) = self.after(close) else {
            return false;
        };
        let mut left = self.before(open);
        if self.kind(left) == Kind::CloseParen && self.role(left) != Role::CastClose {
            let mate = left.map_or(NONE, |left| self.tokens[left].mate);
            if mate == NONE || mate as usize <= self.first {
                return false;
            }
            left = self.before(mate as usize);
        }
        if matches!(
            self.kind(left),
            Kind::Name
                | Kind::Type
                | Kind::Sizeof
                | Kind::Typeof
                | Kind::Constant
                | Kind::CloseSquare
                | Kind::Ellipsis
                | Kind::Asm
                | Kind::New
                | Kind::Requires
                | Kind::Qualifier
        ) || self.role(left) == Role::TemplateClose
        {
            return false;
        }
        let follower = self.tokens[next].kind;
        match follower {
            Kind::Question
            | Kind::AndAnd
            | Kind::Noexcept
            | Kind::Qualifier
            | Kind::Arrow
            | Kind::Throw
            | Kind::Requires => return false,
            Kind::Sizeof | Kind::Number | Kind::Char => return true,
            _ => {}
        }
        let last = self.before(close);
        let could_end_declaration = matches!(
            follower,
            Kind::Equal | Kind::Semicolon | Kind::OpenBrace | Kind::Greater
        );
        if self.is_type_end(last) && !could_end_declaration {
            return !matches!(follower, Kind::Comma | Kind::CloseParen | Kind::Colon);
        }
        let Some(_) = left else {
            return false;
        };
        let inside = &self.tokens[open + 1..close];
        if inside.iter().any(|token| token.role == Role::Binary) {
            return false;
        }
        match follower {
            Kind::Name | Kind::Constant => return true,
            Kind::OpenParen => {
                return self.kind(last) == Kind::Name
                    && last.is_some_and(|last| self.before(last) == Some(open));
            }
            Kind::Not | Kind::Tilde | Kind::Minus | Kind::And | Kind::Star | Kind::Increment => {}
            _ => return false,
        }
        let operand = self
            .after(next)
            .map_or(Kind::End, |at| self.tokens[at].kind);
        let is_named = operand == Kind::Name
            || operand == Kind::Number && !matches!(follower, Kind::And | Kind::Star);
        let is_simple = inside
            .iter()
            .all(|token| matches!(token.kind, Kind::Qualifier | Kind::Name | Kind::Scope));
        is_named && is_simple
    }

    /// Whether the parentheses end like a type, as in `(const T *)` or `(unsigned)`.
    fn is_type_end(&self, last: Option<usize>) -> bool {
        if self.kind(last) == Kind::Type || self.role(last) == Role::TemplateClose {
            return true;
        }
        let mut last = last;
        while self.kind(last) == Kind::Qualifier {
            last = last.and_then(|last| self.before(last));
        }
        self.role(last) == Role::Pointer
    }

    /// Whether an operator after `before` takes one operand.
    pub fn is_unary_place(&self, before: Option<usize>) -> bool {
        matches!(
            self.kind(before),
            Kind::End
                | Kind::Question
                | Kind::OpenParen
                | Kind::OpenSquare
                | Kind::OpenBrace
                | Kind::Comma
                | Kind::Colon
                | Kind::Semicolon
                | Kind::Case
                | Kind::Return
                | Kind::Delete
                | Kind::Throw
                | Kind::Coroutine
                | Kind::Sizeof
                | Kind::Else
        ) || matches!(
            self.role(before),
            Role::CastClose | Role::Unary | Role::Binary | Role::ShiftTail
        )
    }

    pub fn star(&self, at: usize, before: Option<usize>) -> Role {
        let kind = self.tokens[at].kind;
        let Some(earlier) = before else {
            return Role::Unary;
        };
        let last = self.tokens[earlier];
        if last.kind == Kind::Type || last.kind == Kind::Qualifier && !self.is_asm_line() {
            return Role::Pointer;
        }
        if self.in_constraint && kind == Kind::AndAnd {
            return Role::Binary;
        }
        let next = self.after(at);
        let context = self.contexts[self.contexts.len() - 1];
        let is_expression = context.is_expression;
        match self.kind(next) {
            Kind::End
            | Kind::Greater
            | Kind::Arrow
            | Kind::Equal
            | Kind::Comma
            | Kind::CloseParen
            | Kind::Qualifier => return Role::Pointer,
            Kind::Noexcept if !is_expression => return Role::Pointer,
            _ => {}
        }
        if last.kind == Kind::Scope || self.opens_as(before, Role::TypeOpen) {
            return Role::Pointer;
        }
        if self.is_unary_place(before) {
            return Role::Unary;
        }
        if self.kind(next) == Kind::OpenSquare && self.role(next) != Role::LambdaOpen {
            return Role::Pointer;
        }
        if self.kind(next) == Kind::Operator && !is_expression {
            return Role::Pointer;
        }
        if last.kind == Kind::CloseBrace && kind == Kind::Star && (last.mate as usize) < self.first
        {
            return Role::Pointer;
        }
        let is_parameter = !is_expression && context.kind == Kind::OpenParen;
        if last.kind == Kind::CloseParen && is_parameter && self.kind(next) == Kind::Name {
            return Role::Pointer;
        }
        if last.is_literal()
            || matches!(
                last.kind,
                Kind::CloseParen | Kind::CloseSquare | Kind::Constant | Kind::CloseBrace
            )
        {
            return Role::Binary;
        }
        let mut operand = next;
        while self.kind(operand) == Kind::OpenParen {
            operand = operand.and_then(|operand| self.after(operand));
        }
        let is_value = operand.is_some_and(|operand| self.tokens[operand].is_literal());
        let starts_operand = matches!(
            self.kind(operand),
            Kind::Constant
                | Kind::Not
                | Kind::Tilde
                | Kind::Minus
                | Kind::Plus
                | Kind::Increment
                | Kind::Sizeof
        );
        if is_value || starts_operand {
            return Role::Binary;
        }
        if context.is_template && self.kind(next) == Kind::Name {
            return Role::Binary;
        }
        if kind == Kind::AndAnd
            && matches!(self.kind(next), Kind::OpenParen | Kind::Star | Kind::And)
        {
            return Role::Binary;
        }
        let after_next = next.and_then(|next| self.after(next));
        if self.kind(next) == Kind::Name
            && matches!(
                self.kind(after_next),
                Kind::Arrow | Kind::Star | Kind::And | Kind::AndAnd
            )
        {
            return Role::Binary;
        }
        if is_expression {
            return Role::Binary;
        }
        let is_chain = |at: Option<usize>| {
            matches!(
                self.kind(at),
                Kind::End | Kind::And | Kind::Dot | Kind::Arrow | Kind::PointerToMember
            )
        };
        let ends = matches!(self.kind(after_next), Kind::Semicolon) || is_chain(after_next);
        let is_statement = !self.declares
            && kind == Kind::And
            && last.kind == Kind::Name
            && is_chain(self.before(earlier))
            && self.kind(next) == Kind::Name
            && ends;
        if is_statement {
            Role::Binary
        } else {
            Role::Pointer
        }
    }
}
