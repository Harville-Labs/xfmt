use super::Stream;
use crate::swift::{
    item::{
        BLOCK, BreakKind, CLOSE, CONTINUATION, ELECTIVE, IGNORED, Item, MAY_CLOSE, Newlines, OPEN,
        SOFT, SPACE,
    },
    token::Kind,
    tree::{Id, NONE, Node},
};

const CONTINUE: Item = BreakKind::Continue.spaced();
const SAME: Item = BreakKind::Same.spaced();

impl Stream<'_> {
    pub(super) fn visit_statement(&mut self, node: Id, kind: Node) {
        match kind {
            Node::CodeBlockItemList | Node::MemberList => self.items(node),
            Node::LabeledStmt => self.after(self.punctuation(node, Kind::Colon), &[SPACE]),
            Node::IfExpr => self.if_expression(node),
            Node::GuardStmt => self.guard(node),
            Node::ForStmt => self.for_statement(node),
            Node::WhileStmt => {
                self.after(self.keyword(node), &[SPACE]);
                self.conditions(node, 1);
                self.body(node);
            }
            Node::RepeatStmt => self.repeat(node),
            Node::DoStmt => {
                if self.child(node, Node::ThrowsClause).is_some() {
                    self.after(self.keyword(node), &[SAME]);
                }
                self.body(node);
            }
            Node::CatchClause => self.catch(node),
            Node::DeferStmt => self.body(node),
            Node::BreakStmt | Node::ContinueStmt => {
                let label = self.tree.direct_tokens(node).nth(1).unwrap_or(NONE);
                self.before(label, &[CONTINUE]);
            }
            Node::ReturnStmt => {
                if let Some(value) = self.tree.nodes(node).next() {
                    if self.leading_multiline_string(value).is_some() {
                        self.before(self.first(value), &[BLOCK.spaced()]);
                        self.after(self.last(value), &[MAY_CLOSE.spaced()]);
                    } else {
                        self.before(self.first(value), &[CONTINUE]);
                    }
                }
            }
            Node::ThrowStmt => {
                if let Some(value) = self.tree.nodes(node).next() {
                    self.before(self.first(value), &[CONTINUE]);
                }
            }
            Node::YieldStmt | Node::DiscardStmt => self.after(self.keyword(node), &[SPACE]),
            Node::SwitchExpr => self.switch(node),
            Node::SwitchCase => self.switch_case(node),
            Node::CaseLabel => self.case_label(node),
            Node::DefaultLabel => {}
            Node::IfConfigClause => self.condition_clause(node),
            Node::IfConfigDecl => {
                let end = self.punctuation(node, Kind::PoundEndif);
                self.after(end, &[BreakKind::Same.tight()]);
            }
            Node::CodeBlockItem => self.item(node),
            Node::File => {
                let end = [BreakKind::Same.with(1, SOFT)];
                self.after(self.punctuation(node, Kind::Shebang), &end);
                self.after(self.punctuation(node, Kind::Eof), &end);
            }
            Node::Condition => {
                self.before(self.first(node), &[OPEN]);
                let comma = self.punctuation(node, Kind::Comma);
                if comma == NONE {
                    self.after(self.last(node), &[Item::Close]);
                } else {
                    self.after(comma, &[Item::Close, SAME]);
                    self.closes(comma, node);
                }
            }
            _ => self.visit_expression(node, kind),
        }
    }

    fn item(&mut self, node: Id) {
        let value = self
            .child(node, Node::ExpressionStmt)
            .and_then(|statement| self.child(statement, Node::IfExpr));
        if let Some(value) = value
            && let Some(conditions) = self.child(value, Node::ConditionList)
        {
            self.before(
                self.first(conditions),
                &[Item::Open {
                    is_consistent: true,
                }],
            );
            self.after(self.last(value), &[Item::Close]);
        }
    }

    fn condition_clause(&mut self, node: Id) {
        let keyword = self.keyword(node);
        let tree = self.tree;
        let mut parts = tree.nodes(node);
        let condition = if tree.has_token(node, Kind::PoundElse) {
            None
        } else {
            parts.next()
        };
        if condition.is_some() {
            self.after(keyword, &[SPACE]);
        }
        let start = condition.map_or(keyword, |condition| self.last(condition));
        self.after(start, &[BLOCK.spaced(), OPEN]);
        let closing = [CLOSE.with(1, SOFT), Item::Close];
        let last = parts.next().map_or(NONE, |contents| self.last(contents));
        if last == NONE {
            self.before(start + 1, &closing);
        } else {
            self.after(last, &closing);
        }
        if let Some(condition) = condition
            && !self.is_in_chain_condition
        {
            self.before(
                self.first(condition),
                &[Item::DisableBreaking {
                    allows_source: true,
                }],
            );
            self.after(
                self.last(condition),
                &[Item::EnableBreaking, BreakKind::Reset.tight()],
            );
        }
    }

    fn body(&mut self, node: Id) {
        self.braces(self.child(node, Node::CodeBlock), Node::CodeBlockItemList);
    }

    fn conditions(&mut self, node: Id, skipped: usize) {
        let Some(list) = self.child(node, Node::ConditionList) else {
            return;
        };
        let tree = self.tree;
        for condition in tree.nodes(list).skip(skipped) {
            self.before(self.first(condition), &[CONTINUATION.tight()]);
            self.after(self.last(condition), &[MAY_CLOSE.tight()]);
        }
    }

    fn if_expression(&mut self, node: Id) {
        if let Some(list) = self.child(node, Node::ConditionList) {
            self.before(self.first(list), &[OPEN]);
            self.after(self.last(list), &[Item::Close]);
        }
        self.after(self.keyword(node), &[SPACE]);
        self.conditions(node, 1);
        self.body(node);
        let word = self.word(node, "else");
        if word == NONE {
            return;
        }
        let gap = if self.gaps.has_line_comment(word) {
            SAME
        } else {
            SPACE
        };
        self.before(word, &[gap]);
        let tree = self.tree;
        let Some(other) = tree.nodes(node).next_back() else {
            return;
        };
        if self.gaps.has_line_comment(word + 1) {
            self.after(word, &[SAME]);
        } else if tree.is(other, Node::IfExpr) {
            self.after(word, &[SPACE]);
        }
        if tree.is(other, Node::CodeBlock) {
            self.braces(Some(other), Node::CodeBlockItemList);
        }
    }

    fn guard(&mut self, node: Id) {
        self.after(self.keyword(node), &[SPACE]);
        self.conditions(node, 0);
        let word = self.word(node, "else");
        self.before(word, &[BreakKind::Reset.spaced(), OPEN]);
        self.after(word, &[SPACE]);
        if let Some(body) = self.child(node, Node::CodeBlock) {
            self.before(self.first(body), &[Item::Close]);
            self.braces_with(body, Node::CodeBlockItemList, false, ELECTIVE);
        }
    }

    fn for_statement(&mut self, node: Id) {
        let keyword = self.keyword(node);
        let waits = self.word(node, "await");
        if waits == NONE {
            self.after(keyword, &[SPACE]);
        } else {
            self.after(keyword, &[CONTINUE]);
            let tries = self.word(node, "try");
            if tries == NONE {
                self.after(waits, &[CONTINUE]);
            } else {
                self.before(tries, &[OPEN]);
                self.after(tries, &[CONTINUE]);
                self.after(waits, &[Item::Close, CONTINUE]);
            }
        }
        self.after(self.word(node, "case"), &[SPACE]);
        let word = self.word(node, "in");
        self.before(word, &[CONTINUE]);
        self.after(word, &[SPACE]);
        if let Some(annotation) = self.child(node, Node::TypeAnnotation) {
            self.type_annotation(annotation);
        }
        self.body(node);
    }

    pub(super) fn type_annotation(&mut self, annotation: Id) {
        self.after(
            self.punctuation(annotation, Kind::Colon),
            &[CONTINUATION.with(1, IGNORED)],
        );
        self.after(self.last(annotation), &[MAY_CLOSE.tight()]);
    }

    fn repeat(&mut self, node: Id) {
        self.body(node);
        let word = self.word(node, "while");
        self.before(word, &[SPACE]);
        if let Some(body) = self.child(node, Node::CodeBlock) {
            self.before(self.last(body), &[OPEN]);
        }
        self.after(self.last(node), &[Item::Close]);
        self.after(word, &[SPACE]);
    }

    fn catch(&mut self, node: Id) {
        self.before(self.keyword(node), &[SPACE]);
        let tree = self.tree;
        let items = || {
            tree.nodes(node)
                .filter(|item| tree.is(*item, Node::CatchItem))
        };
        if items().count() > 1 {
            for item in items() {
                self.before(self.first(item), &[CONTINUATION.spaced()]);
                self.after(self.last(item), &[MAY_CLOSE.tight()]);
            }
        } else if let Some(item) = items().next() {
            self.before(self.first(item), &[SPACE]);
        }
        self.body(node);
    }

    fn switch(&mut self, node: Id) {
        let keyword = self.keyword(node);
        self.before(keyword, &[OPEN]);
        self.after(keyword, &[SPACE]);
        let open = self.punctuation(node, Kind::LeftBrace);
        self.before(open, &[BreakKind::Reset.spaced()]);
        self.after(open, &[Item::Close]);
        let close = self.punctuation(node, Kind::RightBrace);
        let Some(cases) = self.child(node, Node::SwitchCaseList) else {
            return;
        };
        let tree = self.tree;
        for case in tree.nodes(cases) {
            if tree.is(case, Node::IfConfigDecl) {
                self.before(self.first(case), &[SAME]);
            }
        }
        let newlines = if self.is_completely_empty(cases, close) {
            ELECTIVE
        } else {
            SOFT
        };
        self.before(close, &[BreakKind::Same.with(0, newlines)]);
    }

    fn switch_case(&mut self, node: Id) {
        self.before(self.first(node), &[BreakKind::Same.with(1, SOFT)]);
        if let Some(attribute) = self.child(node, Node::Attribute) {
            self.after(self.last(attribute), &[SPACE]);
        }
        let tree = self.tree;
        let label = tree
            .nodes(node)
            .find(|label| matches!(tree.kind(*label), Node::CaseLabel | Node::DefaultLabel))
            .map_or(NONE, |label| self.last(label));
        self.after(label, &[BreakKind::Reset.tight(), BLOCK.spaced(), OPEN]);
        let closing = [CLOSE.tight(), Item::Close];
        let last = self.last(node);
        if last == label {
            self.before(last + 1, &closing);
        } else {
            self.after(last, &closing);
        }
    }

    fn case_label(&mut self, node: Id) {
        let keyword = self.keyword(node);
        self.before(keyword, &[OPEN]);
        self.after(keyword, &[SPACE]);
        let Some(list) = self.child(node, Node::CaseItemList) else {
            return;
        };
        let tree = self.tree;
        let has_guard = |item: Id| tree.child(item, Node::GuardWhere).is_some();
        let mut items = tree.nodes(list).peekable();
        while let Some(item) = items.next() {
            self.before(self.first(item), &[OPEN]);
            let comma = self.punctuation(item, Kind::Comma);
            if comma == NONE {
                self.after(self.last(item), &[Item::Close]);
                continue;
            }
            let needs_line = !has_guard(item) && items.peek().is_some_and(|next| has_guard(*next));
            let newlines: Newlines = if needs_line { SOFT } else { ELECTIVE };
            self.after(comma, &[Item::Close, BreakKind::Continue.with(1, newlines)]);
        }
        let colon = self.punctuation(node, Kind::Colon);
        self.after(colon, &[Item::Close]);
        self.closes(colon, node);
    }
}
