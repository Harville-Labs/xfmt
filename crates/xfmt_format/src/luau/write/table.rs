use super::{Id, Node, Writer, statement::IGNORE};
use crate::typescript::{Group, When};

impl Writer<'_> {
    /// Whether the first item stands on its own line in the source, which keeps the table open.
    pub(super) fn is_expanded(&self, id: Id) -> bool {
        self.tree.children(id).first().is_some_and(|&first| {
            self.has_newline(self.tree.first(id).end, self.tree.first(first).start)
        })
    }

    /// Writes a table or the type of one.
    pub(super) fn table(&mut self, id: Id) {
        let items = self.tree.children(id);
        let close = self.tree.last(id).start;
        let Some(&last) = items.last() else {
            return self.empty_brackets(close);
        };
        let takes_comma = matches!(
            self.tree.kind(last),
            Node::Item
                | Node::NamedField
                | Node::KeyedField
                | Node::TypeProperty
                | Node::TypeIndexer
        );
        let group = if self.is_expanded(id) {
            Group::Broken
        } else {
            Group::Fits
        };
        self.group(group, |w| {
            w.next();
            w.bracketed(true, close, |w| {
                w.list(items, Self::field);
                if takes_comma {
                    w.doc.word_when(",", When::BROKEN);
                }
                if w.peek().is_separator() {
                    w.skip();
                }
            });
            w.next();
        });
    }

    fn field(&mut self, id: Id) {
        let start = self.tree.first(id).start;
        if self
            .switch_before(start)
            .is_some_and(|at| self.marker(at) == IGNORE)
        {
            return self.untouched(self.tree.tokens_of(id).end);
        }
        let children = self.tree.children(id);
        match self.tree.kind(id) {
            Node::Item => self.expression(children[0]),
            Node::NamedField => {
                self.next();
                self.space();
                self.next();
                self.assigned(children[0]);
            }
            Node::KeyedField => {
                self.next();
                self.key(children[0]);
                self.next();
                self.space();
                self.next();
                self.assigned(children[1]);
            }
            Node::TypeProperty | Node::TypeIndexer => self.property(id),
            _ => self.type_(id),
        }
    }
}
