use super::{
    roles::{Context, Reader},
    token::{Kind, Role},
};

const MAX_TEMPLATES: usize = 100;

impl Reader<'_> {
    pub fn less(&mut self, at: usize, before: Option<usize>) {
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

    pub fn greater(&mut self, at: usize) {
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

fn drop_angles(open: &mut Vec<(usize, Kind)>) {
    while open.last().is_some_and(|&(_, kind)| kind == Kind::Less) {
        open.pop();
    }
}
