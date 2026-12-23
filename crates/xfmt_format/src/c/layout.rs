use super::{
    page::Page,
    shape::Shape,
    token::{Kind, Role},
};

/// How many ranges may be broken inside each other. Real code stays far below it.
const MAX_BREAKS: usize = 1000;

/// Where a range ends and how many columns must stay free after it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Room {
    pub indent: usize,
    /// Where lines that start with an operator go.
    pub operators: usize,
    pub tail: usize,
}

impl Page<'_> {
    pub fn room(&self, indent: usize, tail: usize) -> Room {
        Room {
            indent,
            operators: indent + self.widths.indent,
            tail,
        }
    }

    /// Writes `from..=to`, breaking it by its structure when it is too wide.
    pub fn range(&mut self, from: usize, to: usize, room: Room) {
        let mut from = from;
        while from < to && self.tokens[from].is_comment() {
            self.put(from, room.indent);
            from += 1;
            if self.tokens[from].must_break {
                self.newline_before(from, room.indent);
            }
        }
        if from > to {
            return;
        }
        if self.breaks >= MAX_BREAKS || self.fits(from, to, room.tail) {
            return self.flat(from, to, room.indent);
        }
        self.breaks += 1;
        self.broken(from, to, room);
        self.breaks -= 1;
    }

    fn broken(&mut self, from: usize, to: usize, room: Room) {
        let shape = self.shape(from, to);
        if shape.semicolons > 0 {
            self.items(from, to, room, Kind::Semicolon);
        } else if shape.sections {
            self.sections(from, to, room);
        } else if let Some(colon) = shape.constructor {
            self.bases(from, colon, to, room);
        } else if shape.commas > 0 {
            self.declarators(from, to, room);
        } else if let Some(at) = shape.assignment {
            self.assignment(from, at, to, room);
        } else if shape.ternary {
            self.ternary(from, to, room);
        } else if shape.precedence > 0 {
            self.operands(from, to, room, shape.precedence);
        } else if shape.calls > 1 && self.breaks_chain(from, to, &shape) {
            self.chain(from, to, room);
        } else {
            self.sequence(from, to, room);
        }
    }

    /// Returns the end of the part that ends at `at`, along with the comments that trail it.
    fn with_comments(&self, at: usize, to: usize) -> usize {
        let after = &self.tokens[at + 1..=to];
        let trails = |token: &&super::token::Token| token.is_comment() && token.newlines == 0;
        let count = after.iter().take_while(trails).count();
        match after.get(count) {
            Some(next) if count > 0 && !next.must_break => at,
            _ => at + count,
        }
    }

    /// Returns the end of the part that starts at `from` and ends with a `separator`.
    pub fn part_end(&self, from: usize, to: usize, separator: Kind) -> usize {
        let mut at = from;
        while at <= to {
            if let Some(close) = self.close_of(at, to) {
                at = close + 1;
                continue;
            }
            if self.tokens[at].kind == separator {
                return self.with_comments(at, to);
            }
            at += 1;
        }
        to
    }

    /// Writes one part per line.
    pub fn items(&mut self, from: usize, to: usize, room: Room, separator: Kind) {
        let mut at = from;
        while at <= to {
            let end = self.part_end(at, to, separator);
            if at > from && !self.is_fresh() {
                let is_list = from > 0 && self.tokens[from - 1].kind == Kind::OpenBrace;
                let token = &self.tokens[at];
                let is_blank = token.newlines > 1 && (is_list || token.must_break);
                self.newline(room.indent, is_blank);
            }
            let tail = if end == to { room.tail } else { 0 };
            self.range_in_list(at, end, Room { tail, ..room }, separator);
            at = end + 1;
        }
    }

    /// Writes the operands of inline assembly with a line for each kind.
    pub fn sections(&mut self, from: usize, to: usize, room: Room) {
        let mut start = from;
        let mut at = from;
        while at <= to {
            if let Some(close) = self.close_of(at, to) {
                at = close + 1;
                continue;
            }
            let is_colon = self.tokens[at].role == Role::AsmColon;
            if is_colon && at > start && self.tokens[at - 1].role != Role::AsmColon {
                self.section(start, at - 1, Room { tail: 0, ..room });
                self.newline_before(at, room.indent);
                start = at;
            }
            at += 1;
        }
        self.section(start, to, room);
    }

    fn section(&mut self, from: usize, to: usize, room: Room) {
        let mut at = from;
        while at <= to && self.tokens[at].role == Role::AsmColon {
            self.put(at, room.indent);
            at += 1;
        }
        self.range(at, to, room);
    }

    /// Writes a part and the separator after it.
    fn range_in_list(&mut self, from: usize, to: usize, room: Room, separator: Kind) {
        let mut last = to;
        while last > from && self.tokens[last].is_comment() {
            last -= 1;
        }
        if last > from && self.tokens[last].kind == separator {
            let tail = 1;
            self.range(from, last - 1, Room { tail, ..room });
            self.flat(last, to, room.indent);
        } else if self.tokens[last].kind == separator {
            self.sequence(from, to, room);
        } else {
            self.range(from, to, room);
        }
    }

    pub fn newline_before(&mut self, at: usize, indent: usize) {
        if !self.is_fresh() {
            let token = &self.tokens[at];
            let is_blank = token.newlines > 1 && token.must_break;
            self.newline(indent, is_blank);
        }
    }

    fn operand_room(&self, room: Room) -> Room {
        self.room(room.operators, room.tail)
    }

    fn deeper(&self, room: Room) -> Room {
        self.room(room.indent + self.widths.indent, room.tail)
    }

    fn bases(&mut self, from: usize, colon: usize, to: usize, room: Room) {
        self.range(from, colon - 1, Room { tail: 0, ..room });
        let inner = self.deeper(room);
        self.newline_before(colon, inner.indent);
        if self.fits(colon, to, room.tail) {
            return self.flat(colon, to, inner.indent);
        }
        self.put(colon, inner.indent);
        let indent = inner.indent + 2;
        self.items(colon + 1, to, self.room(indent, room.tail), Kind::Comma);
    }

    /// Writes `int a, b, c` with as many variables on each line as fit.
    fn declarators(&mut self, from: usize, to: usize, room: Room) {
        let inner = self.deeper(room);
        let mut at = from;
        while at <= to {
            let end = self.part_end(at, to, Kind::Comma);
            let tail = if end == to { room.tail } else { 0 };
            if at > from && !self.fits(at, end, tail) {
                self.newline_before(at, inner.indent);
            }
            let room = if at == from { room } else { inner };
            self.range_in_list(at, end, Room { tail, ..room }, Kind::Comma);
            at = end + 1;
        }
    }

    fn assignment(&mut self, from: usize, at: usize, to: usize, room: Room) {
        self.sequence(from, at - 1, Room { tail: 2, ..room });
        self.put(at, room.indent + self.widths.indent);
        let value = at + 1;
        if value > to {
            return;
        }
        let inner = self.deeper(room);
        let first = &self.tokens[value];
        let stays = first.kind == Kind::OpenBrace || first.role == Role::LambdaOpen;
        let is_whole = self.is_whole(value, to);
        let next_line = inner.indent + self.width(value, to) + room.tail;
        let is_text = first.kind == Kind::String && !is_whole;
        if is_text
            || is_whole
                && !stays
                && next_line <= self.widths.line
                && !self.fits(value, to, room.tail)
        {
            self.newline_before(value, inner.indent);
            return self.range(value, to, inner);
        }
        self.range(value, to, room);
    }

    fn ternary(&mut self, from: usize, to: usize, room: Room) {
        let inner = self.operand_room(room);
        let mut start = from;
        let mut at = from;
        while at <= to {
            if let Some(close) = self.close_of(at, to) {
                at = close + 1;
                continue;
            }
            let token = &self.tokens[at];
            if token.kind == Kind::Question || token.role == Role::TernaryColon {
                self.operand(start, at, from, room);
                self.newline_before(at, inner.indent);
                start = at;
            }
            at += 1;
        }
        self.last_operand(start, to, inner);
    }

    /// Writes `start..end`, which begins with an operator unless it is the first part.
    fn operand(&mut self, start: usize, end: usize, from: usize, room: Room) {
        if start == end {
            return;
        }
        let room = Room { tail: 0, ..room };
        if start == from && self.tokens[start].kind == Kind::OpenParen {
            self.range(start, end - 1, self.room(room.operators, 0));
        } else if start == from {
            self.range(start, end - 1, room);
        } else {
            self.last_operand(start, end - 1, self.operand_room(room));
        }
    }

    fn last_operand(&mut self, start: usize, to: usize, room: Room) {
        self.put(start, room.indent);
        self.range(start + 1, to, room);
    }

    /// Writes a line for each operand of the loosest operator.
    fn operands(&mut self, from: usize, to: usize, room: Room, precedence: u8) {
        let inner = self.operand_room(room);
        let mut start = from;
        let mut at = from;
        while at <= to {
            if let Some(close) = self.close_of(at, to) {
                at = close + 1;
                continue;
            }
            if self.precedence(at) == precedence && at > from {
                let next = &self.tokens[at + 1];
                if at < to && next.is_comment() && next.must_break {
                    self.operand(start, at + 1, from, room);
                    at += 1;
                    start = at;
                    continue;
                }
                self.operand(start, at, from, room);
                self.newline_before(at, inner.indent);
                start = at;
                if self.tokens[at].role == Role::ShiftRight && at < to {
                    self.put(at, inner.indent);
                    at += 1;
                    start = at;
                }
            }
            at += 1;
        }
        if start == from {
            return self.sequence(from, to, room);
        }
        self.last_operand(start, to, inner);
    }

    fn breaks_chain(&self, from: usize, to: usize, shape: &Shape) -> bool {
        let Some(last) = shape.last_call else {
            return false;
        };
        let open = (last + 2).min(to);
        shape.calls > 2 || !self.fits(from, open, 0)
    }

    fn chain(&mut self, from: usize, to: usize, room: Room) {
        let inner = self.operand_room(room);
        let mut start = from;
        let mut at = from;
        while at <= to {
            if let Some(close) = self.close_of(at, to) {
                at = close + 1;
                continue;
            }
            if self.is_member_call(at, to) && at > start {
                let is_member = matches!(self.tokens[at].kind, Kind::Arrow | Kind::Dot);
                if is_member {
                    let room = if start == from { room } else { inner };
                    self.sequence(start, at - 1, Room { tail: 0, ..room });
                    self.newline_before(at, inner.indent);
                    start = at;
                }
            }
            at += 1;
        }
        self.sequence(start, to, inner);
    }

    /// Writes tokens one after another, breaking the brackets that don't fit.
    fn sequence(&mut self, from: usize, to: usize, room: Room) {
        let mut wrap = room.indent + if from == to { 0 } else { self.widths.indent };
        if self.tokens[from].kind == Kind::String {
            wrap = self.column;
        }
        let mut at = from;
        let mut is_first = true;
        let name = self.name_to_break_before(from, to, room.tail);
        while at <= to {
            if name == Some(at) {
                self.newline_before(at, room.indent);
            }
            let token = &self.tokens[at];
            let is_text = at > from
                && (token.kind == Kind::String || self.tokens[at - 1].kind == Kind::String);
            if is_text && !token.is_comment() && token.space && !self.fits(at, at, 0) {
                self.newline_before(at, wrap);
            }
            let indent = if is_first { room.indent } else { wrap };
            let Some(close) = self.close_of(at, to) else {
                self.put(at, indent);
                is_first &= self.tokens[at].is_comment() || self.tokens[at].is_island();
                at += 1;
                continue;
            };
            is_first = false;
            if self.tokens[at].role == Role::LambdaBrace {
                self.put(at, indent);
                self.block(at, room.indent);
                at = close + 1;
                continue;
            }
            if self.stays_flat(at, close, to, room) {
                self.flat(at, close, room.indent);
            } else {
                self.bracket(at, close, room);
            }
            at = close + 1;
        }
    }

    /// Returns a declared function's name when the text up to its parentheses is too wide.
    fn name_to_break_before(&self, from: usize, to: usize, tail: usize) -> Option<usize> {
        let mut open = from;
        let mut name = None;
        while open < to && self.tokens[open].role != Role::DeclarationOpen {
            if open > from && self.tokens[open].role == Role::StartOfName {
                name = Some(open);
            }
            open = self.close_of(open, to).unwrap_or(open) + 1;
        }
        if open >= to || !self.is_whole(from, open) {
            return None;
        }
        let holds_nothing = self.tokens[open].mate as usize == open + 1 && self.is_whole(from, to);
        let stays = if holds_nothing {
            self.fits(from, to, tail)
        } else {
            self.fits(from, open, 0)
        };
        if stays {
            return None;
        }
        name
    }
}
