use super::{
    super::{
        layout::{Group, When},
        node::{Kind, Node},
    },
    Writer,
};

/// Where a conditional in parentheses is used at once, as in `(a ? b : c).d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectPlace {
    Nowhere,
    /// Before a `.`, so its closing parenthesis goes on a line of its own.
    Member,
    /// In the value of an assignment, a `return` or a `throw`, so it is indented too.
    Indented,
}

impl Writer<'_> {
    pub(super) fn conditional(&mut self, id: u32, node: &Node) {
        let parent = self.ancestor(0);
        let is_same = |parent: &Node| parent.kind == node.kind;
        let is_test =
            parent.is_some_and(|(_, parent)| is_same(parent) && self.branches(parent)[0] == id);
        let is_nested = !is_test && parent.is_some_and(|(_, parent)| is_same(parent));
        let place = self.object_place(id, node);
        let has_jsx = node.kind == Kind::Conditional && self.is_jsx_conditional(id, node);
        if is_nested {
            return self.conditional_chain(id, node, has_jsx, true);
        }
        self.group(Group::Fits, |w| {
            if place == ObjectPlace::Indented || is_test {
                w.bracketed(When::ALWAYS, |w| {
                    if node.kind == Kind::ConditionalType {
                        return w.conditional_chain(id, node, has_jsx, false);
                    }
                    w.group(Group::Fits, |w| {
                        w.conditional_chain(id, node, has_jsx, false);
                    });
                });
            } else {
                w.conditional_chain(id, node, has_jsx, false);
                if place == ObjectPlace::Member {
                    w.doc.line(false, When::ALWAYS);
                }
            }
        });
    }

    fn object_place(&self, id: u32, node: &Node) -> ObjectPlace {
        if node.kind != Kind::Conditional {
            return ObjectPlace::Nowhere;
        }
        let mut child = id;
        for (parent_id, parent) in (0..).map_while(|distance| self.ancestor(distance)) {
            let is_used = parent.a == child
                && matches!(
                    parent.kind,
                    Kind::Member
                        | Kind::Index
                        | Kind::Call
                        | Kind::New
                        | Kind::NonNull
                        | Kind::Cast
                );
            if parent_id == child {
                continue;
            }
            if !is_used {
                let is_value = child != id
                    && match parent.kind {
                        Kind::Assignment => parent.b == child,
                        Kind::Declarator | Kind::Field => parent.c == child,
                        Kind::Return | Kind::Throw => true,
                        _ => false,
                    };
                if is_value {
                    return ObjectPlace::Indented;
                }
                break;
            }
            child = parent_id;
        }
        match self.ancestor(0) {
            Some((_, parent)) if parent.kind == Kind::Member && parent.a == id => {
                ObjectPlace::Member
            }
            _ => ObjectPlace::Nowhere,
        }
    }

    /// The test, consequent and alternate. A conditional type has two parts before the `?`.
    fn branches(&self, node: &Node) -> [u32; 3] {
        if node.kind == Kind::ConditionalType {
            [node.a, node.c, node.d]
        } else {
            [node.a, node.b, node.c]
        }
    }

    /// Writes a conditional and every one in its alternates, in a loop.
    fn conditional_chain(&mut self, id: u32, node: &Node, has_jsx: bool, is_nested: bool) {
        let depth = self.path.len();
        let (mut at, mut current) = (id, *node);
        let mut is_indented = false;
        let mut aligned = 0;
        loop {
            if at != id {
                self.path.push(at);
            }
            let [test, consequent, alternate] = self.branches(&current);
            self.conditional_test(&current, test, at != id);
            let starts_level = at == id || !self.style.hug;
            if !has_jsx && starts_level && (at != id || !is_nested) {
                if at == id {
                    self.doc.indent(When::ALWAYS);
                    is_indented = true;
                } else {
                    self.doc.align();
                    aligned += 1;
                }
            }
            let start = self.get(consequent).start;
            if self.has_comment_before(start) {
                let end = self.test_end(&current);
                self.trailing_last(end, self.find_after(end, b"?"));
            }
            self.branch_line(has_jsx);
            self.word("? ");
            self.branch(consequent, has_jsx, current.kind);
            self.trailing(self.get(consequent).end, self.get(alternate).start);
            self.branch_line(has_jsx);
            self.word(": ");
            let next = self.get(alternate);
            if next.kind != current.kind {
                self.branch(alternate, has_jsx, current.kind);
                break;
            }
            self.leading_on_own_line_indented(next.start);
            (at, current) = (alternate, *next);
        }
        for _ in 0..aligned {
            self.doc.end_align();
        }
        if is_indented {
            self.doc.dedent(When::ALWAYS);
        }
        self.path.truncate(depth);
    }

    fn branch_line(&mut self, has_jsx: bool) {
        if has_jsx {
            self.word(" ");
        } else {
            self.doc.line(true, When::ALWAYS);
        }
    }

    fn test_end(&self, node: &Node) -> u32 {
        let last = if node.kind == Kind::ConditionalType {
            node.b
        } else {
            node.a
        };
        self.tree.get(last).end
    }

    fn conditional_test(&mut self, node: &Node, test: u32, is_alternate: bool) {
        let indents = match (is_alternate, self.style.hug) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => 2,
        };
        for _ in 0..indents {
            self.doc.align();
        }
        self.node(test);
        if node.kind == Kind::ConditionalType {
            self.word(" extends ");
            self.node(node.b);
        }
        for _ in 0..indents {
            self.doc.end_align();
        }
    }

    fn branch(&mut self, id: u32, has_jsx: bool, kind: Kind) {
        let node = self.get(id);
        if has_jsx && !self.is_nothing(id) {
            self.doc.word_when("(", When::BROKEN);
            self.bracketed(When::ALWAYS, |w| {
                w.leading_on_own_line(node.start);
                w.node(id);
            });
            self.doc.word_when(")", When::BROKEN);
            return;
        }
        self.leading_on_own_line_indented(node.start);
        if node.kind == kind && !has_jsx {
            self.doc.word_when("(", When::FLAT);
        }
        self.aligned(|w| w.node(id));
        if node.kind == kind && !has_jsx {
            self.doc.word_when(")", When::FLAT);
        }
    }

    fn leading_on_own_line_indented(&mut self, start: u32) {
        if self.has_comment_before(start) {
            self.aligned(|w| {
                w.leading_on_own_line(start);
            });
        }
    }

    fn is_nothing(&self, id: u32) -> bool {
        self.is(id, Kind::Name) && matches!(self.text_of(id), b"null" | b"undefined")
    }

    fn is_jsx_conditional(&self, id: u32, node: &Node) -> bool {
        let mut outermost = (id, *node);
        for distance in 0.. {
            match self.ancestor(distance) {
                Some((at, parent)) if parent.kind == Kind::Conditional => {
                    outermost = (at, *parent);
                }
                _ => break,
            }
        }
        let mut current = outermost.1;
        loop {
            let parts = [current.a, current.b, current.c];
            if parts.iter().any(|&part| self.is(part, Kind::Element)) {
                return true;
            }
            let inside = self.tree.get(current.b);
            if inside.kind == Kind::Conditional
                && [inside.a, inside.b, inside.c]
                    .iter()
                    .any(|&part| self.is(part, Kind::Element))
            {
                return true;
            }
            let next = self.get(current.c);
            if next.kind != Kind::Conditional {
                return false;
            }
            current = *next;
        }
    }
}
