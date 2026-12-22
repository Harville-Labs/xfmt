use super::{
    page::Page,
    token::{Kind, NONE, Role},
};

/// What joins the parts of a range of tokens, outside any brackets in it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Shape {
    /// The last operator that gives a value.
    pub assignment: Option<usize>,
    pub ternary: bool,
    pub commas: u32,
    pub semicolons: u32,
    /// The loosest binary operator, where zero stands for none.
    pub precedence: u8,
    pub constructor: Option<usize>,
    /// Whether colons separate the operands of inline assembly.
    pub sections: bool,
    pub calls: u32,
    pub last_call: Option<usize>,
}

impl Page<'_> {
    /// Returns the bracket that closes the one at `at`, if both are in the range.
    pub fn close_of(&self, at: usize, to: usize) -> Option<usize> {
        let token = &self.tokens[at];
        let opens = matches!(
            token.kind,
            Kind::OpenParen | Kind::OpenSquare | Kind::OpenBrace
        ) || token.role == Role::TemplateOpen;
        let mate = token.mate as usize;
        (opens && token.mate != NONE && mate > at && mate <= to).then_some(mate)
    }

    pub fn shape(&self, from: usize, to: usize) -> Shape {
        let mut shape = Shape::default();
        let mut at = from;
        while at <= to {
            let token = &self.tokens[at];
            if let Some(close) = self.close_of(at, to) {
                at = close + 1;
                continue;
            }
            match token.kind {
                Kind::Semicolon if at < to => shape.semicolons += 1,
                Kind::Comma => shape.commas += 1,
                Kind::Equal | Kind::Assign if token.role == Role::Binary && at > from => {
                    shape.assignment = Some(at);
                }
                Kind::Question => shape.ternary = true,
                Kind::Colon if token.role == Role::AsmColon => shape.sections = true,
                Kind::Colon
                    if at > from
                        && matches!(
                            token.role,
                            Role::ConstructorColon | Role::InheritanceColon
                        ) =>
                {
                    shape.constructor.get_or_insert(at);
                }
                Kind::Arrow | Kind::Dot if self.is_member_call(at, to) => {
                    shape.calls += 1;
                    shape.last_call = Some(at);
                }
                _ => {
                    let precedence = self.precedence(at);
                    if precedence > 0 && (shape.precedence == 0 || precedence < shape.precedence) {
                        shape.precedence = precedence;
                    }
                }
            }
            at += 1;
        }
        shape
    }

    pub fn is_member_call(&self, at: usize, to: usize) -> bool {
        at + 2 <= to
            && self.tokens[at + 1].kind == Kind::Name
            && matches!(
                self.tokens[at + 2].role,
                Role::CallOpen | Role::TemplateOpen
            )
    }

    pub fn precedence(&self, at: usize) -> u8 {
        let token = &self.tokens[at];
        if !matches!(token.role, Role::Binary | Role::ShiftRight) {
            return 0;
        }
        match token.kind {
            Kind::OrOr => 1,
            Kind::AndAnd => 2,
            Kind::Or => 3,
            Kind::Xor => 4,
            Kind::And => 5,
            Kind::Equality => 6,
            Kind::Greater if token.role == Role::ShiftRight => 9,
            Kind::Less | Kind::Greater | Kind::Relation => 7,
            Kind::Spaceship => 8,
            Kind::ShiftLeft => 9,
            Kind::Plus | Kind::Minus => 10,
            Kind::Star | Kind::Slash | Kind::Percent => 11,
            _ => 0,
        }
    }
}
