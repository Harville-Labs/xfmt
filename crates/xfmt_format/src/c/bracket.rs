use super::{
    layout::Room,
    page::Page,
    shape::Shape,
    token::{Kind, NONE, Role},
};

impl Page<'_> {
    /// Whether a bracket and what follows it, up to the next place to break, fits.
    pub fn stays_flat(&self, open: usize, close: usize, to: usize, room: Room) -> bool {
        if close == open + 1 {
            return true;
        }
        if self.fits(open, to, room.tail) {
            return true;
        }
        let is_minor = matches!(self.tokens[open].kind, Kind::OpenSquare | Kind::Less);
        let next = (close + 1..=to)
            .take_while(|&at| self.fits(open, at, 0))
            .find(|&at| {
                let token = &self.tokens[at];
                token.kind != Kind::OpenSquare
                    && self.close_of(at, to).is_some_and(|close| close > at + 1)
            });
        match next {
            Some(_) => true,
            None => is_minor && self.fits(open, close, 0),
        }
    }

    pub fn bracket(&mut self, open: usize, close: usize, room: Room) {
        let token = self.tokens[open];
        self.put(open, room.indent + self.widths.indent);
        if close == open + 1 {
            return self.put(close, room.indent);
        }
        let (from, to) = (open + 1, close - 1);
        let shape = self.shape(from, to);
        if token.role == Role::ControlOpen && shape.semicolons == 0 {
            let is_joined = shape.precedence > 0 || shape.ternary || shape.assignment.is_some();
            let mut inner = self.room(room.indent, 1 + room.tail);
            if is_joined || !self.hug {
                inner.indent += self.widths.indent;
            }
            self.range(from, to, inner);
            return self.put(close, room.indent);
        }
        if shape.semicolons == 0 && !shape.sections && self.hugs(from, to, room, &shape) {
            self.hugged(from, to, room);
            return self.put(close, room.indent);
        }
        let is_joined = shape.precedence > 0 || shape.ternary;
        if token.role == Role::Plain && token.kind == Kind::OpenParen && is_joined {
            let is_value = open.checked_sub(1).is_some_and(|before| {
                let before = &self.tokens[before];
                before.kind == Kind::Return || before.role == Role::Unary
            });
            let next = self.tokens[close + 1].kind;
            let ends = matches!(next, Kind::Semicolon | Kind::Comma | Kind::CloseParen);
            if !is_value || !ends {
                self.range(from, to, self.room(room.indent, 1 + room.tail));
                return self.put(close, room.indent);
            }
        }
        let mut inner = self.room(room.indent + self.widths.indent, 0);
        if shape.commas == 0 {
            inner.operators = inner.indent;
        }
        self.newline_before(from, inner.indent);
        let is_list = token.kind == Kind::OpenBrace;
        let ends_with_comma = is_list && token.forced < self.tokens[close].forced;
        let is_enum = token.role == Role::EnumBrace;
        if !ends_with_comma && !is_enum && self.fits(from, to, 0) {
            self.flat(from, to, inner.indent);
        } else if shape.sections {
            self.sections(from, to, inner);
        } else if shape.semicolons > 0 {
            self.items(from, to, inner, Kind::Semicolon);
        } else if self.hug && is_list && self.is_table(from, to) {
            self.fill(from, to, inner);
        } else {
            self.items(from, to, inner, Kind::Comma);
        }
        let (last, closing) = (&self.tokens[to], &self.tokens[close]);
        let is_shift = last.kind == Kind::Greater && closing.kind == last.kind;
        if !is_shift || last.end != closing.start {
            self.newline_before(close, room.indent);
        }
        self.put(close, room.indent);
    }

    /// Whether the last item opens a block or list that can share the bracket's line.
    fn hugs(&self, from: usize, to: usize, room: Room, shape: &Shape) -> bool {
        let mut last = from;
        let mut at = from;
        while at <= to {
            if self.tokens[at].kind == Kind::Comma {
                last = at + 1;
            }
            at = self.close_of(at, to).unwrap_or(at) + 1;
        }
        if last > to || self.tokens[to].is_comment() || self.tokens[from].is_comment() {
            return false;
        }
        let close = &self.tokens[to];
        let open = close.mate as usize;
        if close.mate == NONE || open < last || !self.fits(from, open, 0) {
            return false;
        }
        if close.role == Role::LambdaBrace {
            return true;
        }
        let is_sole = shape.commas == 0;
        let is_simple = shape.precedence == 0 && !shape.ternary && shape.assignment.is_none();
        let fits_next_line = self.is_whole(from, to)
            && room.indent + self.widths.indent + self.width(from, to) <= self.widths.line;
        self.hug
            && is_sole
            && is_simple
            && shape.calls < 2
            && close.kind != Kind::CloseSquare
            && open + 1 < to
            && !fits_next_line
    }

    fn hugged(&mut self, from: usize, to: usize, room: Room) {
        let open = self.tokens[to].mate as usize;
        if open > from {
            self.flat(from, open - 1, room.indent);
        }
        if self.tokens[to].role == Role::LambdaBrace {
            self.put(open, room.indent);
            self.block(open, room.indent);
        } else {
            self.bracket(open, to, room);
        }
    }

    /// Whether a list holds only short plain values, which read better side by side.
    fn is_table(&self, from: usize, to: usize) -> bool {
        const LEAST: usize = 8;
        const WIDEST: u32 = 24;
        let mut values = 0;
        let is_plain = self.tokens[from..=to].iter().all(|token| {
            values += usize::from(token.kind == Kind::Comma);
            matches!(
                token.kind,
                Kind::Comma | Kind::Number | Kind::Char | Kind::Minus | Kind::Name
            ) && token.width <= WIDEST
        });
        is_plain && values >= LEAST
    }

    fn fill(&mut self, from: usize, to: usize, room: Room) {
        let mut at = from;
        while at <= to {
            let end = self.part_end(at, to, Kind::Comma);
            if at > from && !self.fits(at, end, 0) {
                self.newline_before(at, room.indent);
            }
            self.flat(at, end, room.indent);
            at = end + 1;
        }
    }
}
