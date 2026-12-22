use super::token::Kind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Precedence {
    Or,
    And,
    Compare,
    BitwiseOr,
    BitwiseXor,
    BitwiseAnd,
    Shift,
    Additive,
    Multiplicative,
    Power,
}

impl Precedence {
    /// Ranks `and` with `or`, which break together.
    pub(crate) fn for_breaks(kind: Kind) -> Option<Self> {
        Self::of(kind).map(|precedence| precedence.max(Self::And))
    }

    pub(crate) fn of(kind: Kind) -> Option<Self> {
        Some(match kind {
            Kind::Or => Self::Or,
            Kind::And => Self::And,
            Kind::Compare | Kind::In | Kind::Is | Kind::Not => Self::Compare,
            Kind::Pipe => Self::BitwiseOr,
            Kind::Caret => Self::BitwiseXor,
            Kind::Ampersand => Self::BitwiseAnd,
            Kind::Shift => Self::Shift,
            Kind::Plus | Kind::Minus => Self::Additive,
            Kind::Star | Kind::Slash | Kind::DoubleSlash | Kind::Percent | Kind::At => {
                Self::Multiplicative
            }
            Kind::DoubleStar => Self::Power,
            _ => return None,
        })
    }
}
