use super::{
    super::{
        layout::Group,
        node::{Kind, NONE, Node, flag},
    },
    Writer,
};

const TEST_CALLS: [&[u8]; 24] = [
    b"it",
    b"it.only",
    b"it.skip",
    b"describe",
    b"describe.only",
    b"describe.skip",
    b"test",
    b"test.only",
    b"test.skip",
    b"test.step",
    b"test.describe",
    b"test.describe.only",
    b"test.describe.parallel",
    b"test.describe.parallel.only",
    b"test.describe.serial",
    b"test.describe.serial.only",
    b"skip",
    b"xit",
    b"xdescribe",
    b"xtest",
    b"fit",
    b"fdescribe",
    b"ftest",
    b"Deno.test",
];

impl Writer<'_> {
    pub(super) fn call(&mut self, id: u32, node: &Node) {
        if self.is_module_call(node) || self.is_test_call(node) || self.has_lone_template(node) {
            self.node(node.a);
            self.optional(node);
            self.node(node.b);
            return self.flat_arguments(node);
        }
        if matches!(
            self.kind(node.a),
            Some(Kind::Member | Kind::Index | Kind::NonNull | Kind::Call)
        ) && self.chain(id, node)
        {
            return;
        }
        let is_grouped = self.is(node.a, Kind::Call) || self.is_import(node.a);
        if is_grouped {
            self.doc.open(Group::Fits);
        }
        let callee = self.get(node.a);
        if self.is_curried(&callee, node) && !self.has_comment_before(callee.start) {
            self.path.push(node.a);
            self.node(callee.a);
            self.curried_tail(&callee);
            self.path.pop();
        } else {
            self.node(node.a);
        }
        self.call_tail(node);
        if is_grouped {
            self.doc.close();
        }
    }

    fn optional(&mut self, node: &Node) {
        if node.has(flag::OPTIONAL) {
            self.word("?.");
        }
    }

    /// Writes the type arguments and arguments of a call.
    pub(super) fn call_tail(&mut self, node: &Node) {
        self.optional(node);
        self.node(node.b);
        self.arguments(node);
    }

    /// Whether a call has more arguments than the call of its result, as in `a(b, c)(d)`.
    pub(super) fn is_curried(&self, call: &Node, next: &Node) -> bool {
        if call.kind != Kind::Call || next.kind != Kind::Call {
            return false;
        }
        let count = |call: &Node| self.tree.count(self.tree.get(call.c).a);
        count(next) > 0 && count(call) > count(next) && !self.is_test_call(call)
    }

    /// Writes the end of a curried call, whose arguments break with the group around them.
    pub(super) fn curried_tail(&mut self, node: &Node) {
        self.optional(node);
        self.node(node.b);
        let arguments = self.get(node.c);
        self.argument_lines(&arguments, true);
    }

    pub(super) fn is_import(&self, id: u32) -> bool {
        self.is(id, Kind::Name) && self.text_of(id) == b"import"
    }

    pub(super) fn construct(&mut self, _id: u32, node: &Node) {
        self.word("new ");
        self.node(node.a);
        self.node(node.b);
        self.arguments(node);
    }

    /// Whether this is `require("...")` or a module definition, whose arguments never break.
    fn is_module_call(&self, node: &Node) -> bool {
        if !self.is(node.a, Kind::Name) {
            return false;
        }
        let first = self.tree.get(node.c).a;
        match self.text_of(node.a) {
            b"require" => {
                self.is(first, Kind::String) && self.tree.get(first).next == NONE
                    || first != NONE && self.tree.get(first).next != NONE
            }
            b"define" => {
                self.is(node.c, Kind::Arguments)
                    && self.parent_kind() == Some(Kind::ExpressionStatement)
                    && first != NONE
                    && (self.tree.get(first).next == NONE
                        || self.is(first, Kind::String)
                        || self.is(first, Kind::Array)
                        || self.is(self.tree.get(first).next, Kind::Array))
            }
            _ => false,
        }
    }

    pub(super) fn has_lone_template(&self, node: &Node) -> bool {
        let first = self.tree.get(node.c).a;
        if !matches!(self.kind(first), Some(Kind::Template | Kind::Tagged)) {
            return false;
        }
        let argument = self.tree.get(first);
        argument.next == NONE
            && self.has_newline(argument.start, argument.end)
            && !self.has_newline(self.tree.get(node.c).start, argument.start)
            && !self.has_comment_in(self.tree.get(node.c).start, node.end)
    }

    pub(super) fn is_test_call(&self, node: &Node) -> bool {
        if node.kind != Kind::Call || node.has(flag::OPTIONAL) {
            return false;
        }
        let first = self.tree.get(node.c).a;
        if first == NONE {
            return false;
        }
        let second = self.tree.get(first).next;
        if second == NONE {
            let is_setup = matches!(
                self.text_of(node.a),
                b"beforeEach" | b"beforeAll" | b"afterEach" | b"afterAll"
            );
            return is_setup && self.is_angular_wrapper(first);
        }
        let third = self.tree.get(second).next;
        let is_named = matches!(self.kind(first), Some(Kind::Template | Kind::String));
        if !is_named || !TEST_CALLS.contains(&self.text_of(node.a)) {
            return false;
        }
        if third == NONE {
            return self.is_function(second) && self.has_simple_parameters(second)
                || self.is_angular_wrapper(second);
        }
        if self.tree.get(third).next != NONE {
            return false;
        }
        if self.is(second, Kind::Object) {
            return self.is_function(third)
                && self.has_block_body(self.tree.get(third))
                && self.has_simple_parameters(third);
        }
        self.is(third, Kind::Number)
            && self.is_function(second)
            && self.has_block_body(self.tree.get(second))
            && self.has_simple_parameters(second)
    }

    fn has_simple_parameters(&self, function: u32) -> bool {
        let node = self.tree.get(function);
        let signature = if node.kind == Kind::Function {
            node.b
        } else {
            node.a
        };
        let first = self.tree.get(self.tree.get(signature).b).a;
        first == NONE || self.tree.get(first).next == NONE
    }

    fn is_angular_wrapper(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        node.kind == Kind::Call
            && matches!(
                self.text_of(node.a),
                b"async" | b"inject" | b"fakeAsync" | b"waitForAsync"
            )
    }

    pub(super) fn flat_arguments(&mut self, node: &Node) {
        let is_test = self.is_test_call(node);
        self.word("(");
        self.list(self.get(node.c).a, |w, item, child| {
            w.is_test_argument = is_test && w.is_function(item);
            w.node(item);
            w.is_test_argument = false;
            if child.next == NONE {
                w.trailing_last(child.end, node.end - 1);
            } else {
                w.trailing(child.end, w.get(child.next).start);
                w.word(", ");
            }
        });
        self.word(")");
    }
}
