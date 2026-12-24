use super::{IS_DROPPED, Stream};
use crate::swift::{
    item::{BLOCK, BreakKind, CLOSE, ELECTIVE, IGNORED, Item, Newlines, OPEN},
    token::Kind,
    tree::{Id, NONE, Node},
};

const NEXT: Item = BreakKind::Same.spaced();

impl Stream<'_> {
    /// Indents what is between two brackets when it takes more than one line.
    pub(super) fn bracket(&mut self, open: u32, close: u32) {
        self.after(open, &[BLOCK.tight(), OPEN]);
        self.before(close, &[CLOSE.tight(), Item::Close]);
    }

    pub(super) fn parameters(&mut self, clause: Option<Id>, must_break: bool) {
        let Some(clause) = clause else {
            return;
        };
        if self.list_is_empty(clause) {
            return;
        }
        let close = BreakKind::Close { must_break };
        self.after(
            self.punctuation(clause, Kind::LeftParen),
            &[BLOCK.tight(), OPEN],
        );
        self.before(
            self.punctuation(clause, Kind::RightParen),
            &[close.tight(), Item::Close],
        );
    }

    pub(super) fn list_is_empty(&self, clause: Id) -> bool {
        self.tree
            .nodes(clause)
            .next()
            .is_none_or(|list| self.tree.is_empty(list))
    }

    pub(super) fn attributes(&mut self, list: Option<Id>) {
        self.attribute_list(list, false, NEXT, true);
    }

    pub(super) fn attribute_list(
        &mut self,
        list: Option<Id>,
        drops_last_break: bool,
        line_break: Item,
        is_grouped: bool,
    ) {
        let Some(list) = list.filter(|list| !self.tree.is_empty(*list)) else {
            return;
        };
        if is_grouped {
            self.before(self.first(list), &[OPEN]);
        }
        let tree = self.tree;
        let count = tree.children(list).len();
        for (index, element) in tree.nodes(list).enumerate() {
            let is_condition = tree.is(element, Node::IfConfigDecl);
            if index + 1 == count && !(is_condition && count == 1) {
                break;
            }
            if is_condition {
                for clause in tree.nodes(element) {
                    let nested = tree.child(clause, Node::AttributeList);
                    self.attribute_list(nested, true, line_break, is_grouped);
                }
            } else {
                self.after(self.last(element), &[line_break]);
            }
        }
        let items = match (is_grouped, drops_last_break) {
            (true, true) => &[Item::Close][..],
            (true, false) => &[Item::Close, line_break],
            (false, true) => &[],
            (false, false) => &[line_break],
        };
        self.after(self.last(list), items);
    }

    pub(super) fn is_completely_empty(&self, contents: Id, close: u32) -> bool {
        self.tree.is_empty(contents) && !self.gaps.has_comment(close)
    }

    /// Lays out a block whose first list is what its braces hold.
    pub(super) fn braces(&mut self, block: Option<Id>, contents: Node) {
        if let Some(block) = block {
            self.braces_with(block, contents, true, ELECTIVE);
        }
    }

    pub(super) fn braces_with(
        &mut self,
        block: Id,
        contents: Node,
        resets: bool,
        newlines: Newlines,
    ) {
        let open = self.punctuation(block, Kind::LeftBrace);
        let close = self.punctuation(block, Kind::RightBrace);
        let Some(contents) = self.child(block, contents) else {
            return;
        };
        if resets {
            self.before(open, &[BreakKind::Reset.with(1, IGNORED)]);
        }
        self.brace_contents(open, contents, close, newlines);
    }

    fn brace_contents(&mut self, open: u32, contents: Id, close: u32, newlines: Newlines) {
        if self.is_completely_empty(contents, close) {
            self.after(open, &[BLOCK.with(0, newlines)]);
            self.before(close, &[CLOSE.tight()]);
        } else {
            self.after(open, &[BLOCK.with(1, newlines), OPEN]);
            self.before(close, &[CLOSE.spaced(), Item::Close]);
        }
    }

    pub(super) fn accessor_block(&mut self, block: Option<Id>) {
        let Some(block) = block else {
            return;
        };
        let Some(list) = self.child(block, Node::AccessorList) else {
            self.braces(Some(block), Node::CodeBlockItemList);
            return;
        };
        let open = self.punctuation(block, Kind::LeftBrace);
        let close = self.punctuation(block, Kind::RightBrace);
        self.before(open, &[BreakKind::Reset.spaced()]);
        self.brace_contents(open, list, close, ELECTIVE);
    }

    pub(super) fn break_between(&mut self, list: Id, item: Item) {
        let count = self.tree.children(list).len();
        let tree = self.tree;
        for node in tree.nodes(list).take(count.saturating_sub(1)) {
            self.after(self.last(node), &[item]);
        }
    }

    /// Marks a list whose last comma depends on whether it takes more than one line.
    pub(super) fn comma_region(&mut self, list: Id, is_collection: bool) {
        let Some(last) = self.tree.nodes(list).next_back() else {
            return;
        };
        let comma = self.punctuation(last, Kind::Comma);
        self.flag(comma, IS_DROPPED);
        self.before(self.first(list), &[Item::ListStart]);
        let is_dictionary = self.tree.is(list, Node::DictionaryList);
        let end = if comma == NONE || is_dictionary {
            self.last(last)
        } else {
            comma - 1
        };
        self.after(
            end,
            &[Item::ListEnd {
                is_collection,
                has_comma: comma != NONE,
                is_single: self.tree.children(list).len() == 1,
            }],
        );
    }

    /// Lays out the statements of a block or the members of a type.
    pub(super) fn items(&mut self, list: Id) {
        let tree = self.tree;
        let count = tree.children(list).len();
        for (index, item) in tree.nodes(list).enumerate() {
            if self.is_ignored(item) {
                continue;
            }
            self.before(self.first(item), &[OPEN]);
            let has_semicolon = tree.has_token(item, Kind::Semicolon);
            let newlines = if index + 1 < count && !has_semicolon {
                crate::swift::item::SOFT
            } else {
                ELECTIVE
            };
            self.after(
                self.last(item),
                &[
                    Item::Close,
                    BreakKind::Reset.with(u8::from(has_semicolon), newlines),
                ],
            );
        }
    }
}
