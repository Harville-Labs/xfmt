use super::{
    layout::Room,
    page::{INDENT, Page},
    token::{Kind, Role},
};

impl Page<'_> {
    /// Writes `requires ...` after a template's parameters on its own line. Returns what follows.
    pub fn requirement(&mut self, first: usize, last: usize, indent: usize) -> usize {
        let Some(next) = self.after_requirement(first, last) else {
            return first;
        };
        let inner = indent + INDENT;
        xfmt_layout::write_spaces(self.out, inner.saturating_sub(self.column));
        self.column = inner;
        self.range(first, next - 1, Room::new(inner, 0));
        self.newline(indent, false);
        next
    }

    /// Returns the token after a constraint made of names, brackets, `&&` and `||`.
    fn after_requirement(&self, first: usize, last: usize) -> Option<usize> {
        if self.tokens[first].kind != Kind::Requires {
            return None;
        }
        let mut at = first;
        loop {
            at = self.operand_end(at + 1, last)?;
            if !matches!(self.tokens[at].kind, Kind::AndAnd | Kind::OrOr) {
                return Some(at);
            }
        }
    }

    /// Returns the token after `(...)`, `requires (...) {...}` or a name with its arguments.
    fn operand_end(&self, first: usize, last: usize) -> Option<usize> {
        let after = |open: usize| self.tokens[open].mate as usize + 1;
        let kind = |at: usize| (at <= last).then(|| self.tokens[at].kind);
        let end = match kind(first)? {
            Kind::OpenParen => after(first),
            Kind::Requires => {
                let has_parameters = kind(first + 1)? == Kind::OpenParen;
                let body = if has_parameters {
                    after(first + 1)
                } else {
                    first + 1
                };
                (kind(body)? == Kind::OpenBrace).then(|| after(body))?
            }
            Kind::Name => self.name_end(first, last),
            _ => return None,
        };
        (end <= last).then_some(end)
    }

    fn name_end(&self, first: usize, last: usize) -> usize {
        let mut at = first + 1;
        while at <= last {
            let token = &self.tokens[at];
            let follows_scope = self.tokens[at - 1].kind == Kind::Scope;
            if token.role == Role::TemplateOpen {
                at = token.mate as usize + 1;
            } else if token.kind == Kind::Scope || follows_scope {
                at += 1;
            } else {
                break;
            }
        }
        at
    }
}
