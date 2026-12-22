use super::{Bracket, INDENT, LIMIT, MAX_DEPTH, Place, Reader};
use crate::python::{head::Head, token::Kind};

impl Reader<'_> {
    pub(super) fn open(&mut self, kind: Kind) -> Option<bool> {
        let after_operand = self.previous.ends_operand();
        let is_statement = self.depth == 0;
        let has_parameters = matches!(self.head, Head::Def | Head::Class);
        let spaced = !after_operand && self.spaced_after();
        let spaced = if self.previous == Kind::Assign {
            self.assign_spaced
        } else {
            spaced
        };
        let (place, close) = match kind {
            Kind::OpenBracket if has_parameters && is_statement => {
                (Place::TypeParameters, Kind::CloseBracket)
            }
            Kind::OpenBracket if after_operand => (Place::Index, Kind::CloseBracket),
            Kind::OpenBracket => (Place::Collection, Kind::CloseBracket),
            Kind::OpenBrace if after_operand => return None,
            Kind::OpenBrace => (Place::Collection, Kind::CloseBrace),
            _ if self.head == Head::Def && is_statement && after_operand => {
                (Place::Parameters, Kind::CloseParen)
            }
            _ if after_operand => (Place::Arguments, Kind::CloseParen),
            _ => (Place::Group, Kind::CloseParen),
        };
        if self.is_exponent {
            return None;
        }
        self.is_simple_operand = false;
        if !after_operand {
            self.current.after_unary = self.previous_unary;
        }
        let mut is_doubtful = false;
        if place == Place::Group {
            let imports = self.previous == Kind::Import && self.head == Head::From;
            let explodes = self.byte(self.at) == b'\n';
            let is_redundant = is_statement || self.previous == Kind::OpenParen;
            if is_redundant && !imports {
                let is_target = self.head == Head::For && self.previous != Kind::In;
                if is_target || matches!(self.head, Head::Del | Head::With | Head::Raise) {
                    return None;
                }
                is_doubtful = !self.follows_operator();
                if self.previous == Kind::End || explodes && !is_doubtful {
                    return None;
                }
            } else if imports && !explodes {
                return None;
            }
            self.current.simple |= imports;
        }
        self.current.tokens = self.current.tokens.saturating_add(2);
        if self.depth == MAX_DEPTH {
            return None;
        }
        self.buffers.outer[self.depth] = self.current;
        self.depth += 1;
        self.current = Bracket {
            is_doubtful,
            ..Bracket::at(place, close)
        };
        self.previous = kind;
        self.previous_unary = false;
        Some(spaced)
    }

    pub(super) fn close(&mut self, kind: Kind) -> Option<()> {
        self.end_slice()?;
        let closed = self.current;
        if closed.close != kind {
            return None;
        }
        let trails_comma = self.previous == Kind::Comma;
        let is_single_tuple = closed.place == Place::Group && closed.commas == 1;
        let is_right = if closed.exploded && is_single_tuple {
            false
        } else if closed.exploded {
            trails_comma && closed.has_lines || closed.is_left
        } else {
            !trails_comma || is_single_tuple
        };
        if !is_right {
            return None;
        }
        if self.head == Head::Class && self.previous == Kind::OpenParen {
            return None;
        }
        if self.after_explosion && closed.commas > 0 {
            return None;
        }
        self.needs_operator = closed.is_doubtful && closed.commas == 0 && closed.strings == 0;
        self.is_simple_operand = false;
        self.depth -= 1;
        self.current = self.buffers.outer[self.depth];
        self.after_explosion |= closed.exploded;
        self.current.simple &= self.previous == Kind::OpenParen;
        Some(())
    }

    /// Checks that a bracket at the end of its line may have its elements on lines of their
    /// own: everything around it on this line has to stay as it is.
    pub(super) fn explode(&mut self) -> Option<()> {
        let mut inner = self.current;
        for outer in self.buffers.outer[..self.depth].iter().rev() {
            if !outer.simple {
                return None;
            }
            if outer.place == Place::Statement || outer.exploded {
                break;
            }
            let hugs = matches!(outer.place, Place::Arguments | Place::Collection)
                && outer.commas == 0
                && !outer.annotated
                && inner.place != Place::Index;
            if !hugs || !self.hug {
                return None;
            }
            inner = *outer;
        }
        self.current.exploded = true;
        self.indent += INDENT;
        Some(())
    }

    /// Whether this line holds one string and the next line goes on with another.
    pub(super) fn joins_next_string(&self) -> bool {
        let is_string = self.previous == Kind::String && self.current.tokens == 1;
        let next = self.source[self.at + 1..].trim_ascii_start();
        is_string
            && matches!(self.current.place, Place::Arguments | Place::Group)
            && !self.current.has_lines
            && self.current.commas == 0
            && matches!(
                next,
                [b'"' | b'\'', ..] | [b'f' | b'r' | b'b', b'"' | b'\'', ..]
            )
    }

    /// Accepts contents that take one line of their own and have no comma after them.
    pub(super) fn leave_contents(&mut self, end: usize) -> Option<()> {
        let bracket = self.current;
        let shares_line = match bracket.place {
            Place::Arguments => true,
            Place::Collection => bracket.commas == 0,
            Place::Group => bracket.strings > 0,
            _ => false,
        };
        let outer = self.buffers.outer[self.depth - 1];
        let stands_alone = outer.place == Place::Statement || outer.exploded;
        if !shares_line || !stands_alone || bracket.has_lines || self.after_explosion {
            return None;
        }
        if bracket.strings > 0 {
            let is_string = bracket.tokens == 1 && self.previous == Kind::String;
            if !is_string || bracket.strings as usize + end - self.line_start <= LIMIT {
                return None;
            }
        }
        self.current.is_left = true;
        self.joined = Some((bracket.header + bracket.strings) as usize + end - self.first);
        Some(())
    }

    pub(super) fn follows_operator(&self) -> bool {
        matches!(
            self.previous,
            Kind::Plus
                | Kind::Minus
                | Kind::Star
                | Kind::Slash
                | Kind::DoubleSlash
                | Kind::Percent
                | Kind::Shift
                | Kind::Ampersand
                | Kind::Caret
                | Kind::Pipe
                | Kind::Compare
                | Kind::And
                | Kind::Or
                | Kind::Not
        )
    }
}
