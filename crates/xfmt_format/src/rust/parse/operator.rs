use super::{super::token::Kind, Parser};

/// How tightly an operator binds. A larger number binds tighter.
pub(super) const ASSIGN: u8 = 1;
pub(super) const RANGE: u8 = 2;
pub(super) const OR: u8 = 3;
pub(super) const COMPARE: u8 = 5;
pub(super) const CAST: u8 = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Operator {
    pub(super) kind: Kind,
    pub(super) level: u8,
    pub(super) tokens: u8,
}

impl Parser<'_> {
    pub(super) fn operator(&self) -> Option<Operator> {
        let kind = self.kind();
        let (level, tokens) = match kind {
            Kind::Star | Kind::Slash | Kind::Percent => (11, 1),
            Kind::Plus | Kind::Minus => (10, 1),
            Kind::Lt | Kind::Gt => self.angle_operator(kind),
            Kind::And => (8, 1),
            Kind::Caret => (7, 1),
            Kind::Or => (6, 1),
            Kind::EqEq | Kind::NotEq => (COMPARE, 1),
            Kind::AndAnd => (4, 1),
            Kind::OrOr => (OR, 1),
            Kind::DotDot | Kind::DotDotEq | Kind::DotDotDot => (RANGE, 1),
            Kind::Eq
            | Kind::PlusEq
            | Kind::MinusEq
            | Kind::StarEq
            | Kind::SlashEq
            | Kind::PercentEq
            | Kind::CaretEq
            | Kind::AndEq
            | Kind::OrEq => (ASSIGN, 1),
            Kind::As => (CAST, 1),
            _ => return None,
        };
        Some(Operator {
            kind,
            level,
            tokens,
        })
    }

    fn angle_operator(&self, kind: Kind) -> (u8, u8) {
        let next = if self.is_joined(1) {
            self.peek(1)
        } else {
            Kind::End
        };
        if next == Kind::Eq {
            (COMPARE, 2)
        } else if next != kind {
            (COMPARE, 1)
        } else if self.peek(2) == Kind::Eq && self.is_joined(2) {
            (ASSIGN, 3)
        } else {
            (9, 2)
        }
    }

    pub(super) fn bump_operator(&mut self, operator: Operator) {
        for _ in 0..operator.tokens {
            self.bump();
        }
    }

    pub(super) fn can_start_expression(&self) -> bool {
        match self.kind() {
            Kind::OpenBrace => self.allows_struct,
            Kind::Name
            | Kind::Lifetime
            | Kind::Number
            | Kind::Text
            | Kind::Character
            | Kind::Async
            | Kind::Break
            | Kind::Const
            | Kind::Continue
            | Kind::Crate
            | Kind::For
            | Kind::If
            | Kind::Let
            | Kind::Loop
            | Kind::Match
            | Kind::Move
            | Kind::Return
            | Kind::SelfValue
            | Kind::SelfType
            | Kind::Static
            | Kind::Super
            | Kind::Boolean
            | Kind::Unsafe
            | Kind::While
            | Kind::Underscore
            | Kind::OpenParen
            | Kind::OpenBracket
            | Kind::PathSep
            | Kind::Pound
            | Kind::Minus
            | Kind::Star
            | Kind::Not
            | Kind::And
            | Kind::AndAnd
            | Kind::Or
            | Kind::OrOr
            | Kind::Lt
            | Kind::DotDot
            | Kind::DotDotEq => true,
            _ => false,
        }
    }
}
