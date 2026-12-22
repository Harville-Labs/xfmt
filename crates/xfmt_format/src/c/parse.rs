use super::{
    lex::problem,
    line::{Draft, Frame, Line, List, Scope, column},
    token::{Kind, NONE, Role, Token},
};
use crate::Unformattable;

const MAX_DEPTH: u16 = 200;

#[derive(Debug, Clone, Copy)]
struct Branch {
    top: u32,
    draft: Draft,
    /// The state at the end of the first branch that can be compiled.
    kept: Option<(u32, Draft)>,
}

/// Groups tokens into lines and pairs their brackets.
#[derive(Debug, Default)]
pub(super) struct Outline {
    pub lines: Vec<Line>,
    pub lists: Vec<List>,
    scopes: Vec<Scope>,
    branches: Vec<Branch>,
}

pub(super) struct Parser<'a> {
    pub source: &'a [u8],
    pub tokens: &'a mut Vec<Token>,
    pub outline: &'a mut Outline,
    pub at: usize,
    pub top: u32,
    pub draft: Draft,
    ids: u32,
}

type Step = Result<(), Unformattable>;

impl<'a> Parser<'a> {
    pub fn new(source: &'a [u8], tokens: &'a mut Vec<Token>, outline: &'a mut Outline) -> Self {
        outline.lines.clear();
        outline.lists.clear();
        outline.scopes.clear();
        outline.branches.clear();
        outline.lists.push(List {
            first: NONE,
            last: NONE,
        });
        outline.scopes.push(Scope {
            parent: NONE,
            frame: Frame::Root,
            open: NONE,
            depth: 0,
            level: 0,
            outer_level: 0,
            list: 0,
            draft: Draft::new(0),
        });
        Self {
            source,
            tokens,
            outline,
            at: 0,
            top: 0,
            draft: Draft::new(0),
            ids: 0,
        }
    }

    pub fn run(mut self) -> Step {
        loop {
            let token = self.tokens[self.at];
            match token.kind {
                Kind::End => break,
                _ if token.is_comment() => self.comment(),
                _ if token.is_island() => self.island(token.kind),
                _ if self.draft.count == 0 => self.start()?,
                _ => self.proceed()?,
            }
        }
        if !self.draft.is_empty() {
            self.end_line(self.at - 1);
        }
        while let Frame::Body(_) = self.scope().frame {
            self.pop();
        }
        if self.top != 0 {
            let open = self.scope().open as usize;
            let offset = self.tokens[open].start as usize;
            return Err(problem(offset, "a bracket is never closed"));
        }
        self.level_comments();
        Ok(())
    }

    pub fn scope(&self) -> &Scope {
        &self.outline.scopes[self.top as usize]
    }

    /// Whether the scope holds declarations rather than statements.
    pub fn declares(&self) -> bool {
        matches!(
            self.scope().frame,
            Frame::Root
                | Frame::Block(
                    Role::RecordBrace | Role::NamespaceBrace | Role::ExternBrace,
                    _
                )
        )
    }

    pub fn is_at_statement(&self) -> bool {
        !matches!(self.scope().frame, Frame::Bracket(_))
    }

    pub fn push(&mut self, frame: Frame, open: usize, level: u16, outer_level: u16) -> Step {
        let (depth, list) = (self.scope().depth + 1, self.scope().list);
        if depth > MAX_DEPTH {
            let offset = self.tokens[self.at].start as usize;
            return Err(problem(offset, "code is nested more than 200 levels deep"));
        }
        self.outline.scopes.push(Scope {
            parent: self.top,
            frame,
            open: open as u32,
            depth,
            level,
            outer_level,
            list,
            draft: self.draft,
        });
        self.top = self.outline.scopes.len() as u32 - 1;
        Ok(())
    }

    /// Starts reading the lines of a block inside an expression.
    pub fn enter_expression_block(&mut self, open: usize) -> Step {
        let head = if self.opens_requirements(open) {
            Kind::Requires
        } else {
            Kind::End
        };
        self.push(Frame::Block(Role::LambdaBrace, head), open, 0, 0)?;
        let list = self.outline.lists.len() as u32;
        self.outline.lists.push(List {
            first: NONE,
            last: NONE,
        });
        self.outline.scopes[self.top as usize].list = list;
        self.tokens[open].lines = list;
        self.draft = self.fresh();
        Ok(())
    }

    pub fn fresh(&mut self) -> Draft {
        self.ids += 1;
        Draft::new(self.ids)
    }

    pub fn pop(&mut self) -> Scope {
        let scope = *self.scope();
        self.top = scope.parent;
        scope
    }

    pub fn next_code(&self, from: usize) -> Kind {
        let rest = &self.tokens[from..];
        let next = rest
            .iter()
            .find(|token| !token.is_comment() && !token.is_island());
        next.map_or(Kind::End, |token| token.kind)
    }

    /// Reads one token into the line.
    pub fn take(&mut self) -> usize {
        let at = self.at;
        if self.draft.first == NONE {
            self.draft.first = at as u32;
        }
        self.draft.count += 1;
        self.at += 1;
        at
    }

    fn comment(&mut self) {
        if self.draft.first != NONE {
            self.at += 1;
            return;
        }
        let first = self.at;
        self.draft.first = first as u32;
        let last = self.comments_after(first);
        self.at = last + 1;
        let next = self.tokens[self.at];
        let joins = next.newlines == 0 && !matches!(next.kind, Kind::End | Kind::CloseBrace);
        if !joins || next.is_island() {
            self.end_line(last);
        }
    }

    /// Returns the last comment that belongs on the line that ends at `last`.
    fn comments_after(&self, last: usize) -> usize {
        let mut end = last;
        while self.tokens[end + 1].is_comment() && self.tokens[end + 1].newlines == 0 {
            end += 1;
        }
        let trails = end > 0 && self.tokens[end].newlines == 0;
        while trails && continues_comment(self.source, self.tokens, end + 1) {
            end += 1;
        }
        end
    }

    /// Ends the line at `last`, along with the comments that trail it, if it holds anything.
    pub fn end_line(&mut self, last: usize) {
        if self.draft.is_empty() {
            self.draft = self.fresh();
            return;
        }
        let last = self.comments_after(last);
        let scope = *self.scope();
        let outdent = match self.draft.head {
            Kind::Case | Kind::Default | Kind::Access | Kind::Goto => 1,
            _ => 0,
        };
        let is_directive = self.tokens[self.draft.first as usize].is_island();
        let level = if is_directive {
            0
        } else {
            scope.level.saturating_sub(outdent)
        };
        self.add_line(last, level);
    }

    pub fn add_line(&mut self, last: usize, level: u16) {
        let scope = *self.scope();
        let declares = self.declares();
        let index = self.outline.lines.len() as u32;
        self.outline.lines.push(Line {
            first: self.draft.first,
            last: last as u32,
            next: NONE,
            list: scope.list,
            level,
            continues: self.draft.continues,
            declares,
        });
        let list = &mut self.outline.lists[scope.list as usize];
        if list.last == NONE {
            list.first = index;
        } else {
            self.outline.lines[list.last as usize].next = index;
        }
        list.last = index;
        self.at = last + 1;
        self.draft = self.fresh();
    }

    /// Reads a preprocessor line or a run of lines that is kept as it is.
    fn island(&mut self, kind: Kind) {
        let is_open = !self.draft.is_empty();
        match kind {
            Kind::IfDirective => {
                let (top, draft) = (self.top, self.draft);
                self.outline.branches.push(Branch {
                    top,
                    draft,
                    kept: None,
                });
            }
            Kind::ElseDirective => return self.next_branch(),
            Kind::EndDirective => return self.end_branches(),
            _ => {}
        }
        if is_open {
            self.at += 1;
            return;
        }
        self.island_line();
        if kind == Kind::Verbatim {
            self.complete();
        }
    }

    fn island_line(&mut self) {
        let draft = self.draft;
        self.draft.first = self.at as u32;
        self.end_line(self.at);
        if draft.count > 0 {
            self.draft = draft;
        }
    }

    fn follows_skipped(&self) -> bool {
        let before = self
            .at
            .checked_sub(1)
            .map(|before| self.tokens[before].kind);
        before == Some(Kind::Skipped)
    }

    fn next_branch(&mut self) {
        let Some(branch) = self.outline.branches.last().copied() else {
            return self.island_line();
        };
        let was_skipped = self.follows_skipped();
        if branch.kept.is_none() && !was_skipped {
            let kept = Some((self.top, self.draft));
            if let Some(branch) = self.outline.branches.last_mut() {
                branch.kept = kept;
            }
        }
        self.resume(branch.top, branch.draft);
    }

    fn end_branches(&mut self) {
        let was_skipped = self.follows_skipped();
        let state = match self.outline.branches.pop() {
            Some(Branch {
                kept: Some(kept), ..
            }) => kept,
            Some(Branch { top, draft, .. }) if was_skipped => (top, draft),
            _ => (self.top, self.draft),
        };
        self.resume(state.0, state.1);
    }

    /// Goes back to an earlier state, after writing the directive that is next.
    fn resume(&mut self, top: u32, draft: Draft) {
        if self.draft.id == draft.id && !self.draft.is_empty() {
            self.top = top;
            self.draft = draft;
            self.at += 1;
            return;
        }
        if !self.draft.is_empty() {
            let next = self.at;
            self.end_line(next - 1);
            self.at = next;
        }
        self.top = top;
        self.draft = self.fresh();
        self.island_line();
        if draft.count > 0 {
            self.draft = Draft {
                id: self.draft.id,
                first: NONE,
                continues: true,
                ..draft
            };
        }
    }

    /// Gives a comment the level of the line below it when the two were aligned.
    fn level_comments(&mut self) {
        let mut next: Vec<Option<(usize, u16)>> = vec![None; self.outline.lists.len()];
        for index in (0..self.outline.lines.len()).rev() {
            let line = self.outline.lines[index];
            let first = self.tokens[line.first as usize];
            let starts_line = first.newlines > 0 || line.first == 0;
            let own = starts_line.then(|| column(self.source, &first));
            let below = &mut next[line.list as usize];
            if self.tokens[line.last as usize].is_comment()
                && first.is_comment()
                && let Some((column_below, level)) = *below
                && own == Some(column_below)
            {
                self.outline.lines[index].level = level;
                continue;
            }
            let is_near = first.newlines <= 1
                && !matches!(
                    first.kind,
                    Kind::CloseBrace | Kind::Skipped | Kind::Verbatim
                );
            let level = self.outline.lines[index].level;
            *below = own.filter(|_| is_near).map(|own| (own, level));
        }
    }
}

/// Whether the comment at `at` goes on from the one before it, which follows code on its line.
fn continues_comment(source: &[u8], tokens: &[Token], at: usize) -> bool {
    may_continue_comment(tokens, at)
        && column(source, &tokens[at]) >= column(source, &tokens[at - 1])
}

/// Whether the comment at `at` can go on from the one before it, wherever the two stand.
pub(super) fn may_continue_comment(tokens: &[Token], at: usize) -> bool {
    let (above, comment) = (&tokens[at - 1], &tokens[at]);
    let opens = above.newlines == 0
        && at >= 2
        && (tokens[at - 2].is_directive()
            || matches!(
                tokens[at - 2].kind,
                Kind::OpenParen | Kind::OpenSquare | Kind::OpenBrace | Kind::Colon
            ));
    above.kind == Kind::LineComment
        && comment.kind == Kind::LineComment
        && comment.newlines == 1
        && !opens
}
