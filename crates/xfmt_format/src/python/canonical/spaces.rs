use super::{Place, Reader, Slice};
use crate::python::{head::Head, token::Kind};

impl Reader<'_> {
    /// Whether a token has a space before it, or nothing where the quick check gives up. It
    /// must agree with `spacing::annotate`.
    pub(super) fn space_before(&mut self, kind: Kind, is_spaced: bool) -> Option<bool> {
        let previous = self.previous;
        let after_operand = previous.ends_operand();
        let is_first = self.count == 0;
        if self.needs_operator {
            if kind.ends_operand() || matches!(kind, Kind::Comma | Kind::Colon | Kind::Assign) {
                return None;
            }
            self.needs_operator = false;
        }
        if self.after_explosion
            && !(kind.closes()
                || kind == Kind::Comma
                || kind == Kind::Colon && self.depth == 0
                || kind == Kind::Arrow)
        {
            return None;
        }
        if self.previous == Kind::Colon && self.current.slice == Slice::Open && kind != Kind::Colon
        {
            self.current.slice = if is_spaced {
                Slice::Loose
            } else {
                Slice::Tight
            };
        }
        let mut unary = false;
        let spaced = match kind {
            Kind::Name if previous == Kind::Ellipsis && self.head == Head::From => false,
            Kind::Name | Kind::Number | Kind::String | Kind::Ellipsis => {
                let has_strings = self.current.strings > 0;
                if after_operand
                    || kind == Kind::String && self.is_exponent
                    || kind != Kind::String && has_strings
                {
                    return None;
                }
                if previous != Kind::Dot {
                    self.current.after_unary = self.previous_unary;
                    self.is_simple_operand = matches!(kind, Kind::Name | Kind::Number);
                }
                self.spaced_after()
            }
            Kind::Dot => {
                if previous == Kind::Number || self.byte(self.at).is_ascii_digit() {
                    return None;
                }
                self.head == Head::From && self.count == 1
            }
            Kind::Comma if self.current.strings > 0 => return None,
            Kind::Comma => {
                self.current.annotated = false;
                self.end_slice()?;
                self.current.commas = self.current.commas.saturating_add(1);
                let is_lost = self.after_explosion && !self.current.exploded;
                self.after_explosion = false;
                let is_shared = self.current.exploded && !self.ends_line();
                self.current.is_shared |= is_shared;
                if is_lost || is_shared && self.current.has_lines {
                    return None;
                }
                false
            }
            Kind::CloseParen | Kind::CloseBracket | Kind::CloseBrace => {
                self.close(kind)?;
                false
            }
            Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace => return self.open(kind),
            Kind::Colon => self.colon(is_spaced)?,
            Kind::Assign => {
                if previous == Kind::Comma {
                    return None;
                }
                self.assign_spaced = self.spaces_assign();
                self.assign_spaced
            }
            Kind::At if is_first => {
                self.head = Head::Decorator;
                unary = true;
                false
            }
            Kind::Star if self.count == 1 && self.head == Head::Except => return None,
            Kind::Star | Kind::DoubleStar | Kind::Minus | Kind::Plus | Kind::Tilde
                if !after_operand =>
            {
                unary = true;
                self.spaced_after()
            }
            Kind::DoubleStar => self.power(is_spaced)?,
            Kind::Await => {
                if self.source.get(self.at + 1) == Some(&b'(') {
                    return None;
                }
                self.spaced_after()
            }
            Kind::Lambda => {
                self.current.lambdas += 1;
                self.current.simple = false;
                self.spaced_after()
            }
            Kind::In if previous == Kind::Comma => return None,
            Kind::And
            | Kind::Or
            | Kind::Not
            | Kind::In
            | Kind::Is
            | Kind::If
            | Kind::Else
            | Kind::For
            | Kind::As
            | Kind::From
            | Kind::Import
            | Kind::Yield
            | Kind::Async
            | Kind::Keyword => {
                self.current.simple &= is_first;
                if previous == Kind::Dot {
                    self.head == Head::From
                } else {
                    self.spaced_after()
                }
            }
            Kind::End => return None,
            Kind::Arrow => {
                self.after_explosion = false;
                true
            }
            _ => {
                self.current.simple &= kind == Kind::AugmentedAssign;
                true
            }
        };
        let spaced = if previous == Kind::Assign {
            self.assign_spaced
        } else {
            spaced
        };
        match kind {
            Kind::Comma | Kind::Colon => {
                self.current.tokens = 0;
                self.current.simple = self.depth > 0;
            }
            Kind::Assign => self.current.simple = true,
            _ => self.current.tokens = self.current.tokens.saturating_add(u16::from(!unary)),
        }
        self.is_exponent &= unary
            || matches!(
                kind,
                Kind::Name | Kind::Number | Kind::Dot | Kind::DoubleStar
            );
        self.previous = kind;
        self.previous_unary = unary;
        Some(spaced)
    }

    /// Whether `**` has spaces, which it loses between two simple operands.
    pub(super) fn power(&mut self, spaced: bool) -> Option<bool> {
        if self.current.after_unary || self.is_exponent || spaced == self.is_simple_operand {
            return None;
        }
        self.is_exponent = !spaced;
        Some(spaced)
    }

    pub(super) fn spaced_after(&self) -> bool {
        let starts_bound = self.previous == Kind::Colon && self.current.slice == Slice::Tight
            || self.previous == Kind::DoubleStar && self.is_exponent;
        !self.previous_unary
            && !starts_bound
            && !matches!(
                self.previous,
                Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace | Kind::Dot | Kind::End
            )
    }

    pub(super) fn spaces_assign(&self) -> bool {
        self.current.lambdas == 0
            && match self.current.place {
                Place::Statement | Place::TypeParameters => true,
                Place::Parameters => self.current.annotated,
                _ => false,
            }
    }

    pub(super) fn colon(&mut self, is_spaced: bool) -> Option<bool> {
        let previous = self.previous;
        let bracket = &mut self.current;
        if bracket.lambdas > 0 {
            bracket.lambdas -= 1;
            return (self.source.get(self.at + 1) != Some(&b'(')).then_some(false);
        }
        bracket.annotated = true;
        if bracket.place != Place::Index {
            return (previous != Kind::Comma || self.depth > 0).then_some(false);
        }
        bracket.has_long_bound |= bracket.tokens > 1;
        if bracket.tokens == 0 {
            if bracket.slice == Slice::None {
                bracket.slice = Slice::Open;
            }
            return Some(previous == Kind::Comma);
        }
        let slice = if is_spaced {
            Slice::Loose
        } else {
            Slice::Tight
        };
        if matches!(bracket.slice, Slice::None | Slice::Open) {
            bracket.slice = slice;
        }
        (bracket.slice == slice).then_some(is_spaced)
    }

    /// Checks that a slice has spaces around its colons only for a bound of several tokens.
    pub(super) fn end_slice(&mut self) -> Option<()> {
        let bracket = &mut self.current;
        let has_long_bound = bracket.has_long_bound || bracket.tokens > 1;
        let slice = std::mem::replace(&mut bracket.slice, Slice::None);
        bracket.has_long_bound = false;
        let is_right = match slice {
            Slice::None | Slice::Open => true,
            Slice::Tight => !has_long_bound,
            Slice::Loose => has_long_bound,
        };
        is_right.then_some(())
    }
}
