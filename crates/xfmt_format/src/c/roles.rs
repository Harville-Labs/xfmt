use super::{
    line::Line,
    token::{Kind, NONE, Role, Token},
};

const MAX_TEMPLATES: usize = 100;

#[derive(Debug, Clone, Copy)]
pub(super) struct Context {
    pub open: u32,
    pub kind: Kind,
    /// Whether `a * b` here multiplies, where it would otherwise declare `b`.
    pub is_expression: bool,
    pub is_template: bool,
    pub is_asm: bool,
    pub ternaries: u16,
}

/// Works out what each token of a line does.
pub(super) struct Reader<'a> {
    pub tokens: &'a mut [Token],
    pub contexts: &'a mut Vec<Context>,
    pub first: usize,
    pub last: usize,
    pub declares: bool,
    pub is_cpp: bool,
    /// How far template brackets have been looked for.
    templates_until: usize,
    head: Kind,
    in_constructor: bool,
    /// Whether the line opens or names a class or an enum, so a colon lists what it is based on.
    names_record: bool,
}

impl<'a> Reader<'a> {
    pub fn new(
        tokens: &'a mut [Token],
        contexts: &'a mut Vec<Context>,
        line: &Line,
        is_cpp: bool,
    ) -> Self {
        let first = line.first as usize;
        Self {
            first,
            last: line.last as usize,
            declares: line.declares,
            is_cpp,
            templates_until: 0,
            head: Kind::End,
            in_constructor: false,
            names_record: tokens[first..=line.last as usize].iter().any(|token| {
                matches!(token.role, Role::RecordBrace | Role::EnumBrace)
                    && token.kind == Kind::OpenBrace
            }),
            tokens,
            contexts,
        }
    }

    pub fn run(&mut self) {
        self.contexts.clear();
        self.contexts.push(Context {
            open: NONE,
            kind: Kind::End,
            is_expression: false,
            is_template: false,
            is_asm: false,
            ternaries: 0,
        });
        let mut at = self.first;
        while at <= self.last {
            let token = self.tokens[at];
            if token.is_comment() || token.is_island() {
                at += 1;
                continue;
            }
            if self.head == Kind::End {
                self.head = match token.kind {
                    Kind::CloseBrace => Kind::End,
                    kind => kind,
                };
            }
            self.read(at, token);
            if self.tokens[at].role == Role::LambdaBrace && token.kind == Kind::OpenBrace {
                at = token.mate as usize;
                self.tokens[at].role = Role::LambdaBrace;
            }
            at += 1;
        }
    }

    /// Returns the code token before `at`, if the line has one.
    pub fn before(&self, at: usize) -> Option<usize> {
        let earlier = self.tokens[self.first..at].iter();
        let is_code = |token: &Token| !token.is_comment() && !token.is_island();
        earlier.rev().position(is_code).map(|back| at - 1 - back)
    }

    pub fn after(&self, at: usize) -> Option<usize> {
        let later = self.tokens[at + 1..=self.last].iter();
        let is_code = |token: &Token| !token.is_comment() && !token.is_island();
        { later }.position(is_code).map(|ahead| at + 1 + ahead)
    }

    pub fn kind(&self, at: Option<usize>) -> Kind {
        at.map_or(Kind::End, |at| self.tokens[at].kind)
    }

    pub fn role(&self, at: Option<usize>) -> Role {
        at.map_or(Role::Plain, |at| self.tokens[at].role)
    }

    pub fn context(&mut self) -> &mut Context {
        let last = self.contexts.len() - 1;
        &mut self.contexts[last]
    }

    fn read(&mut self, at: usize, token: Token) {
        let before = self.before(at);
        if self.kind(before) == Kind::Operator && !names_type(token.kind) {
            return self.operator_name(at, token.kind);
        }
        match token.kind {
            Kind::OpenParen => self.open_paren(at, before),
            Kind::OpenSquare => self.open_square(at, before),
            Kind::OpenBrace => self.open_brace(at),
            Kind::CloseParen | Kind::CloseSquare | Kind::CloseBrace => self.close(at, before),
            Kind::Less => self.less(at, before),
            Kind::Greater => self.greater(at),
            Kind::Star | Kind::And | Kind::AndAnd => {
                let role = self.star(at, before);
                self.tokens[at].role = role;
            }
            Kind::Plus | Kind::Minus => {
                let is_unary = self.is_unary_place(before);
                self.tokens[at].role = if is_unary { Role::Unary } else { Role::Binary };
            }
            Kind::Not | Kind::Tilde => self.tokens[at].role = Role::Unary,
            Kind::Increment => {
                let follows_value = matches!(
                    self.kind(before),
                    Kind::Name | Kind::CloseParen | Kind::CloseSquare | Kind::Constant
                );
                if !follows_value || self.role(before) == Role::CastClose {
                    self.tokens[at].role = Role::Unary;
                }
            }
            Kind::Equal | Kind::Assign => self.assignment(at),
            Kind::ShiftLeft => {
                self.tokens[at].role = Role::Binary;
                self.context().is_expression = true;
            }
            Kind::OrOr
            | Kind::Or
            | Kind::Xor
            | Kind::Equality
            | Kind::Relation
            | Kind::Spaceship
            | Kind::Slash
            | Kind::Percent => self.tokens[at].role = Role::Binary,
            Kind::Return | Kind::Throw | Kind::Coroutine | Kind::Case => {
                self.context().is_expression = true;
            }
            Kind::Comma => self.comma(at),
            Kind::Semicolon => {
                if self.head == Kind::For && self.contexts.len() == 2 {
                    self.context().is_expression = true;
                }
            }
            Kind::Question => {
                self.context().ternaries += 1;
                self.context().is_expression = true;
                self.tokens[at].role = Role::Binary;
            }
            Kind::Colon => self.colon(at, before),
            Kind::Arrow => {
                let ends_parameters = matches!(self.kind(before), Kind::CloseParen)
                    || matches!(self.kind(before), Kind::Noexcept | Kind::Qualifier);
                let is_name = !self.context().is_expression && self.declares;
                if ends_parameters && (self.after_lambda(before) || is_name) {
                    self.tokens[at].role = Role::TrailingArrow;
                    self.context().is_expression = false;
                }
            }
            Kind::Dot => {
                let starts_item = matches!(self.kind(before), Kind::OpenBrace | Kind::Comma);
                if starts_item && self.context().kind == Kind::OpenBrace {
                    self.tokens[at].role = Role::DesignatorDot;
                }
            }
            Kind::Name => self.name(at, before),
            _ => {}
        }
    }

    fn operator_name(&mut self, at: usize, kind: Kind) {
        self.tokens[at].role = Role::OperatorName;
        match kind {
            Kind::Greater => {
                let next = self.tokens[at + 1];
                if next.kind == Kind::Greater && next.start == self.tokens[at].end {
                    self.tokens[at + 1].role = Role::OperatorName;
                }
            }
            Kind::OpenParen | Kind::OpenSquare => {
                let close = self.tokens[at].mate as usize;
                if close == at + 1 {
                    self.contexts.push(Context {
                        open: at as u32,
                        kind,
                        is_expression: false,
                        is_template: false,
                        is_asm: false,
                        ternaries: 0,
                    });
                }
            }
            _ => {}
        }
    }

    fn after_lambda(&self, close: Option<usize>) -> bool {
        let Some(close) = close.filter(|&close| self.tokens[close].kind == Kind::CloseParen) else {
            return self.kind(close) != Kind::Name;
        };
        let open = self.before(self.tokens[close].mate as usize);
        matches!(self.role(open), Role::LambdaClose)
    }

    fn assignment(&mut self, at: usize) {
        self.tokens[at].role = Role::Binary;
        let starts_alias = matches!(self.head, Kind::Using | Kind::Return);
        let is_type_default = self.context().is_template && {
            let name = self.before(at);
            let keyword = name.and_then(|name| self.before(name));
            matches!(
                self.kind(keyword),
                Kind::Typename | Kind::Struct | Kind::Ellipsis
            )
        };
        if starts_alias || is_type_default {
            return;
        }
        self.context().is_expression = true;
        self.declared_before(at);
    }

    /// Turns the stars of `T *a = ...` into pointers, now that the line is known to declare `a`.
    fn declared_before(&mut self, at: usize) {
        let mut index = at;
        while let Some(before) = self.before(index) {
            let token = self.tokens[before];
            match token.kind {
                Kind::Comma | Kind::Semicolon | Kind::Return | Kind::Equal | Kind::Assign => {
                    return;
                }
                Kind::CloseParen | Kind::CloseSquare => {
                    index = token.mate as usize;
                    if index == NONE as usize || index < self.first {
                        return;
                    }
                    continue;
                }
                Kind::OpenParen | Kind::OpenBrace | Kind::OpenSquare => return,
                Kind::Star | Kind::And | Kind::AndAnd if token.role != Role::Pointer => {
                    let earlier = self.before(before);
                    let has_type = earlier.is_some_and(|earlier| {
                        !matches!(self.tokens[earlier].kind, Kind::Equal | Kind::OpenParen)
                            && earlier >= self.first
                    });
                    if has_type {
                        self.tokens[before].role = Role::Pointer;
                    }
                }
                _ => {}
            }
            index = before;
        }
    }

    fn comma(&mut self, at: usize) {
        self.pointers_before(at);
        if self.declares && !self.in_constructor && !self.context().is_template {
            let is_declaration = matches!(self.context().kind, Kind::End);
            if is_declaration {
                self.context().is_expression = false;
            }
        }
    }

    /// Turns the stars just before `at` into pointers, as in `f(T *, U *)`.
    pub fn pointers_before(&mut self, at: usize) {
        let mut index = at;
        while let Some(before) = self.before(index) {
            if !matches!(
                self.tokens[before].kind,
                Kind::Star | Kind::And | Kind::AndAnd
            ) {
                return;
            }
            self.tokens[before].role = Role::Pointer;
            index = before;
        }
    }

    fn name(&mut self, at: usize, before: Option<usize>) {
        if self.context().is_expression || self.tokens[at].role == Role::Macro {
            return;
        }
        let follows_type = match self.kind(before) {
            Kind::Name | Kind::Type | Kind::Qualifier => true,
            Kind::Star | Kind::And | Kind::AndAnd => self.role(before) == Role::Pointer,
            Kind::Greater => self.role(before) == Role::TemplateClose,
            Kind::CloseParen => self.role(before) == Role::AttributeClose,
            _ => false,
        };
        if follows_type {
            self.tokens[at].role = Role::StartOfName;
        }
    }

    fn colon(&mut self, at: usize, before: Option<usize>) {
        if self.tokens[at].role != Role::Plain {
            if self.tokens[at].role == Role::ConstructorColon {
                self.in_constructor = true;
                self.context().is_expression = true;
            } else if self.tokens[at].role == Role::TernaryColon {
                self.context().ternaries = self.context().ternaries.saturating_sub(1);
            }
            return;
        }
        let head = self.head;
        let depth = self.contexts.len();
        let context = self.context();
        let role = if context.ternaries > 0 {
            context.ternaries -= 1;
            Role::TernaryColon
        } else if context.is_asm {
            Role::AsmColon
        } else if head == Kind::For && depth == 2 {
            self.context().is_expression = true;
            Role::RangeColon
        } else if depth == 1 && self.names_record {
            Role::InheritanceColon
        } else if self.kind(before) == Kind::Name || depth == 1 {
            self.context().is_expression = true;
            Role::BitFieldColon
        } else {
            Role::Plain
        };
        self.tokens[at].role = role;
    }

    fn less(&mut self, at: usize, before: Option<usize>) {
        if self.tokens[at].role == Role::TemplateOpen {
        } else if at < self.templates_until || !self.may_open_template(before) {
            self.tokens[at].role = Role::Binary;
            return;
        } else {
            self.find_templates(at);
            if self.tokens[at].role != Role::TemplateOpen {
                self.tokens[at].role = Role::Binary;
                return;
            }
        }
        self.contexts.push(Context {
            open: at as u32,
            kind: Kind::Less,
            is_expression: false,
            is_template: true,
            is_asm: false,
            ternaries: 0,
        });
    }

    fn may_open_template(&self, before: Option<usize>) -> bool {
        self.is_cpp
            && matches!(
                self.kind(before),
                Kind::Name | Kind::Template | Kind::CppCast | Kind::Operator | Kind::CloseSquare
            )
    }

    /// Pairs the angle brackets from `start` on, as far as they can hold template arguments.
    fn find_templates(&mut self, start: usize) {
        let starts_in_expression = self.context().is_expression && self.head != Kind::Template;
        let mut open = vec![(start, Kind::Less)];
        let mut at = start + 1;
        while at <= self.last && !open.is_empty() {
            let token = self.tokens[at];
            let is_nested = open
                .iter()
                .rev()
                .take(2)
                .any(|&(_, kind)| kind != Kind::Less);
            let ends = match token.kind {
                Kind::Less => {
                    let before = self.before(at);
                    if open.len() < MAX_TEMPLATES && self.may_open_template(before) {
                        open.push((at, Kind::Less));
                    }
                    false
                }
                Kind::Greater => {
                    self.close_template(&mut open, at);
                    false
                }
                Kind::OpenParen | Kind::OpenSquare | Kind::OpenBrace => {
                    open.push((at, token.kind));
                    false
                }
                Kind::CloseParen | Kind::CloseSquare | Kind::CloseBrace => {
                    drop_angles(&mut open);
                    open.pop();
                    false
                }
                Kind::Semicolon | Kind::Return | Kind::ShiftLeft => true,
                Kind::Question | Kind::Colon | Kind::Assign | Kind::OrOr => {
                    starts_in_expression || is_nested
                }
                Kind::AndAnd => {
                    let next = self.kind(self.after(at));
                    (starts_in_expression || is_nested)
                        && !matches!(next, Kind::Greater | Kind::Comma | Kind::CloseParen)
                }
                _ => false,
            };
            if ends {
                drop_angles(&mut open);
            }
            at += 1;
        }
        self.templates_until = at;
    }

    fn close_template(&mut self, open: &mut Vec<(usize, Kind)>, at: usize) {
        let next = &self.tokens[at + 1];
        let is_shift = next.kind == Kind::Greater && next.start == self.tokens[at].end;
        let Some(&(opener, Kind::Less)) = open.last() else {
            return;
        };
        let is_nested = open.len() > 1 && open[open.len() - 2].1 == Kind::Less;
        let was_shift = self.tokens[at - 1].kind == Kind::Greater
            && self.tokens[at - 1].role == Role::Plain
            && self.tokens[at - 1].end == self.tokens[at].start;
        if is_shift && !is_nested || was_shift {
            return;
        }
        open.pop();
        self.tokens[opener].role = Role::TemplateOpen;
        self.tokens[opener].mate = at as u32;
        self.tokens[at].role = Role::TemplateClose;
        self.tokens[at].mate = opener as u32;
    }

    fn greater(&mut self, at: usize) {
        if self.tokens[at].role == Role::OperatorName {
            return;
        }
        if self.tokens[at].role == Role::TemplateClose {
            self.pointers_before(at);
            if self.contexts.len() > 1 {
                self.contexts.pop();
            }
            return;
        }
        let token = self.tokens[at];
        let before = self.tokens[at.max(1) - 1];
        let is_adjacent = before.kind == Kind::Greater && before.end == token.start;
        self.tokens[at].role = Role::Binary;
        if is_adjacent && before.role == Role::Binary && at > self.first {
            self.tokens[at - 1].role = Role::ShiftRight;
            self.tokens[at].role = Role::ShiftTail;
        }
    }
}

/// Whether a token after `operator` starts a type to convert to.
fn names_type(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Name
            | Kind::Type
            | Kind::Qualifier
            | Kind::Struct
            | Kind::Enum
            | Kind::Scope
            | Kind::Typename
            | Kind::Typeof
    )
}

fn drop_angles(open: &mut Vec<(usize, Kind)>) {
    while open.last().is_some_and(|&(_, kind)| kind == Kind::Less) {
        open.pop();
    }
}
