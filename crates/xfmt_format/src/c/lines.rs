use super::{
    line::Line,
    measure::{joined_width, statement_width},
    page::Page,
    token::{Kind, NONE, Role},
};

impl Page<'_> {
    /// Writes the file's own lines.
    pub fn document(&mut self) {
        self.fresh_lines = 1;
        self.list(0, 0);
        self.end_line();
        let end = self
            .out
            .iter()
            .rposition(|&byte| byte != b'\n' && byte != b' ');
        self.out.truncate(end.map_or(0, |end| end + 1));
        if !self.out.is_empty() {
            self.out.push(b'\n');
        }
    }

    fn list(&mut self, list: u32, base: usize) {
        let mut index = self.lists[list as usize].first;
        let mut before = None;
        while index != NONE {
            let line = self.lines[index as usize];
            let indent = base + usize::from(line.level) * self.widths.indent;
            if before.is_some() || !self.out.is_empty() {
                let is_blank = before.is_some_and(|before| self.has_blank(&before, &line));
                self.start_line(indent, is_blank);
            }
            self.line(&line, indent);
            before = Some(line);
            index = line.next;
            if let Some(last) = self.join_body(&line, indent) {
                before = Some(self.lines[last as usize]);
                index = self.lines[last as usize].next;
            }
        }
    }

    fn start_line(&mut self, indent: usize, is_blank: bool) {
        if !self.is_fresh() {
            self.newline(indent, is_blank);
        }
    }

    fn has_blank(&self, before: &Line, line: &Line) -> bool {
        let (first, last) = (
            &self.tokens[line.first as usize],
            &self.tokens[before.last as usize],
        );
        let opener = &self.tokens[before.first as usize];
        let is_label = |line: &Line| {
            let first = &self.tokens[line.first as usize];
            first.kind == Kind::Access && self.tokens[line.last as usize].kind == Kind::Colon
        };
        if is_label(line) {
            return first.newlines > 1 && last.kind != Kind::OpenBrace
                || matches!(last.kind, Kind::Semicolon | Kind::CloseBrace);
        }
        let keeps = |role: Role| matches!(role, Role::NamespaceBrace | Role::ExternBrace);
        first.newlines > 1
            && !is_label(before)
            && (last.kind != Kind::OpenBrace || keeps(last.role))
            && (first.kind != Kind::CloseBrace || keeps(first.role))
            && !(opener.kind == Kind::OpenBrace && before.first == before.last)
    }

    fn line(&mut self, line: &Line, indent: usize) {
        let (mut first, last) = (line.first as usize, line.last as usize);
        let indent = if line.continues && self.tokens[first].kind != Kind::CloseBrace {
            indent + self.widths.indent
        } else {
            indent
        };
        if self.is_fresh() && self.column != indent && !self.out.is_empty() {
            self.column = indent;
        }
        while self.tokens[first].is_comment() && first < last {
            self.put(first, indent);
            first += 1;
        }
        let mut end = last;
        while end > first && self.tokens[end].is_comment() && !self.tokens[end].must_break {
            end -= 1;
        }
        if self.tokens[first].kind == Kind::Template {
            first = self.template_heads(first, end, indent);
        }
        let ends_block = matches!(self.tokens[end].kind, Kind::OpenBrace | Kind::Semicolon);
        if ends_block && end > first {
            let tail = usize::from(self.tokens[end].space) + 1;
            self.range(first, end - 1, self.room(indent, tail));
            let is_brace = self.tokens[end].kind == Kind::OpenBrace;
            self.flat(
                end,
                end,
                indent + if is_brace { 0 } else { self.widths.indent },
            );
        } else {
            self.range(first, end, self.room(indent, 0));
        }
        for at in end + 1..=last {
            self.put(at, indent);
        }
    }

    /// Writes each `template <...>` on its own line and returns where the declaration starts.
    fn template_heads(&mut self, first: usize, last: usize, indent: usize) -> usize {
        let open = first + 1;
        let close = self.tokens[open].mate as usize;
        if self.tokens[open].role != Role::TemplateOpen || close >= last {
            return first;
        }
        self.range(first, close, self.room(indent, 0));
        self.newline(indent, false);
        self.requirement(close + 1, last, indent)
    }

    /// Writes the body of a short function on the line of its header.
    fn join_body(&mut self, line: &Line, indent: usize) -> Option<u32> {
        let open = self.tokens[line.last as usize];
        let joins_empty = matches!(
            open.role,
            Role::FunctionBrace | Role::RecordBrace | Role::NamespaceBrace | Role::ExternBrace
        );
        if open.kind != Kind::OpenBrace || !joins_empty || line.next == NONE {
            return None;
        }
        let next = self.lines[line.next as usize];
        if next.first == open.mate {
            self.flat(next.first as usize, next.last as usize, 0);
            return Some(line.next);
        }
        let last = self.lines.get(next.next as usize)?;
        let is_one_line =
            self.column == indent + self.width(line.first as usize, line.last as usize);
        if open.role != Role::FunctionBrace || last.first != open.mate || !is_one_line {
            return None;
        }
        let width = statement_width(self.tokens, &next, self.widths.line)? as usize;
        let closing = &self.tokens[last.first as usize..=last.last as usize];
        let closing: usize = closing.iter().map(|token| token.width as usize + 1).sum();
        if self.column + 1 + width + closing > self.widths.line {
            return None;
        }
        self.out.push(b' ');
        self.column += 1;
        self.flat(next.first as usize, next.last as usize, 0);
        self.out.push(b' ');
        self.column += 1;
        self.flat(last.first as usize, last.last as usize, 0);
        Some(next.next)
    }

    /// Writes the lines and the closing brace of a block whose opening brace was just written.
    pub fn block(&mut self, open: usize, indent: usize) {
        let brace = self.tokens[open];
        let close = brace.mate as usize;
        let is_joined = joined_width(
            self.tokens,
            self.lines,
            self.lists,
            brace.lines,
            self.widths.line,
        )
        .filter(|&width| self.column + width as usize + 3 <= self.widths.line);
        match is_joined {
            Some(0) => {}
            Some(_) => {
                let list = self.lists[brace.lines as usize];
                let line = self.lines[list.first as usize];
                self.out.push(b' ');
                self.column += 1;
                self.flat(line.first as usize, line.last as usize, 0);
                self.out.push(b' ');
                self.column += 1;
            }
            None => {
                self.list(brace.lines, indent + self.widths.indent);
                self.newline(indent, false);
            }
        }
        self.put(close, indent);
    }
}
