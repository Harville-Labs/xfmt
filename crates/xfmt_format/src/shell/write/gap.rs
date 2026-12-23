use super::{Shape, Writer};
use crate::shell::token::{Kind, Token};

/// What goes between a token and the one before it.
impl Writer<'_> {
    /// Writes the space or the line break in front of a token.
    pub(super) fn before(&mut self, index: usize) {
        let token = self.tokens[index];
        if token.starts_command() {
            self.start_command(index);
            return;
        }
        if token.is_glued() {
            return;
        }
        let shape = self.top().shape;
        if matches!(shape, Shape::Array | Shape::Test) {
            let is_first = self.top().is_empty;
            self.mark_filled();
            if token.is_on_new_line() || self.page.must_break {
                self.page
                    .new_line(token.lines > 1 && !(is_first && self.keeps_groups));
            } else if !self.follows_opening(index) {
                self.page.space();
            }
            return;
        }
        if self.follows_operator(index) {
            return;
        }
        match self.tokens[index - 1].kind {
            Kind::Redirect | Kind::HeredocRedirect => {
                if self.needs_space_after_redirect(index) {
                    self.page.space();
                }
                return;
            }
            Kind::PatternOpen => return,
            _ => {}
        }
        if self.page.must_break {
            self.page.new_line(false);
        } else if token.has(Token::CONTINUES) {
            if shape != Shape::Command {
                self.push(Shape::Command, false, true);
            }
            self.page.push(b" \\");
            self.page.new_line(false);
        } else {
            self.page.space();
        }
    }

    fn follows_opening(&self, index: usize) -> bool {
        matches!(
            self.tokens[index - 1].kind,
            Kind::ArrayOpen | Kind::TestParenthesisOpen
        )
    }

    /// Writes the break after `&&`, `||` or `|`, and returns whether one of them comes before.
    fn follows_operator(&mut self, index: usize) -> bool {
        let Some(operator) = self.operator.take() else {
            return false;
        };
        let breaks = self.page.must_break
            || self.tokens[operator].is_on_new_line()
            || self.tokens[index].is_on_new_line();
        if breaks {
            self.page.new_line(false);
        } else {
            self.page.space();
        }
        true
    }

    /// Writes `&&`, `||` or `|` at the end of its line, wherever the author broke the line.
    pub(super) fn operator(&mut self, index: usize) {
        self.pop_commands();
        if self.top().shape != Shape::Chain {
            self.push(Shape::Chain, false, false);
        }
        self.page.space();
        self.page.text(&self.tokens[index]);
        self.operator = Some(index);
        let next = self.tokens.get(index + 1);
        let breaks = self.tokens[index].is_on_new_line()
            || next.is_some_and(|next| next.is_on_new_line() || next.kind == Kind::Comment);
        if (breaks || self.page.levels.is_deeper()) && !self.top().is_indented {
            self.page.levels.push();
            self.top_mut().is_indented = true;
        }
    }

    pub(super) fn test_operator(&mut self, index: usize) {
        self.page.space();
        self.page.text(&self.tokens[index]);
        let moves_break = self.tokens[index].is_on_new_line();
        if moves_break && !self.tokens[index + 1].is_on_new_line() {
            self.page.must_break = true;
        }
    }

    fn start_command(&mut self, index: usize) {
        let token = self.tokens[index];
        if matches!(self.top().shape, Shape::Chain | Shape::Command) {
            self.pop_to(Shape::Block);
        }
        let frame = *self.top();
        self.mark_filled();
        if frame.shape == Shape::Case {
            if frame.is_broken || token.is_on_new_line() || self.page.must_break {
                self.page
                    .new_line(token.lines > 1 && !(frame.is_empty && self.keeps_groups));
            } else {
                self.page.space();
            }
            return;
        }
        if frame.is_empty {
            if self.page.must_break || frame.is_broken {
                self.page.new_line(token.lines > 1 && !self.keeps_groups);
            } else if self.wants_space_after_opening(index) {
                self.page.space();
            }
            return;
        }
        let stays =
            !frame.is_broken || (!token.is_on_new_line() && leaves(token.text(self.source)));
        if self.page.must_break || !stays {
            self.page.new_line(token.lines > 1);
        } else {
            self.semicolon(index);
            self.page.space();
        }
    }

    fn wants_space_after_opening(&self, index: usize) -> bool {
        let Some(open) = index.checked_sub(1).map(|open| self.tokens[open].kind) else {
            return false;
        };
        let first = self.tokens[index].kind;
        !matches!(open, Kind::SubshellOpen | Kind::SubstitutionOpen)
            || matches!(first, Kind::SubshellOpen | Kind::Arithmetic)
    }

    /// Ends a command on its line. A `&` already does.
    pub(super) fn semicolon(&mut self, index: usize) {
        let ends = index > 0
            && matches!(
                self.tokens[index - 1].kind,
                Kind::Background | Kind::BranchEnd
            );
        if !ends {
            self.page.push(b";");
        }
    }

    /// Whether the target of a redirection would run into its operator.
    fn needs_space_after_redirect(&self, index: usize) -> bool {
        let operator = self.tokens[index - 1].text(self.source);
        let target = self.tokens[index];
        target.kind == Kind::SubstitutionOpen && matches!(target.text(self.source), b"<(" | b">(")
            || operator == b"<<" && target.text(self.source).starts_with(b"-")
    }
}

/// Whether a command ends the block or skips an argument, so that it may share a line.
fn leaves(name: &[u8]) -> bool {
    matches!(
        name,
        b"exit" | b"return" | b"shift" | b"break" | b"continue"
    )
}
