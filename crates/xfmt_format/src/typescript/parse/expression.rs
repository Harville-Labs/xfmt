use super::{
    super::{
        node::{Kind as Shape, Links, NONE, flag},
        token::{Kind, Word},
    },
    Parser,
};

impl Parser<'_, '_> {
    pub(super) fn expression(&mut self) -> u32 {
        let start = self.start();
        let first = self.assignment();
        if !self.is(Kind::Comma) {
            return first;
        }
        let mut items = Links::new();
        items.push(self.tree, first);
        while self.eat(Kind::Comma) {
            let item = self.assignment();
            items.push(self.tree, item);
        }
        let mut node = self.node(Shape::Sequence, start);
        node.a = items.first;
        self.tree.add(node)
    }

    /// Reads an expression inside brackets, where `in` is always an operator.
    pub(super) fn enclosed(&mut self, read: impl FnOnce(&mut Self) -> u32) -> u32 {
        let no_in = std::mem::replace(&mut self.no_in, false);
        let in_consequent = std::mem::replace(&mut self.in_consequent, false);
        let id = read(self);
        self.no_in = no_in;
        self.in_consequent = in_consequent;
        id
    }

    pub(super) fn assignment(&mut self) -> u32 {
        self.nested(Self::assignment_inner)
    }

    fn assignment_inner(&mut self) -> u32 {
        if self.is_word(Word::Yield) {
            return self.yielded();
        }
        let start = self.start();
        let test = self.binary(0);
        if self.is_open_arrow(test) {
            return test;
        }
        if self.is(Kind::Question) && !self.is_optional_parameter() {
            return self.conditional(start, test);
        }
        if self.is(Kind::Greater) {
            self.lexer.reread_greater();
        }
        let op = self.kind();
        if !op.is_assignment() {
            return test;
        }
        self.bump();
        let value = self.assignment();
        let mut node = self.node(Shape::Assignment, start);
        node.op = op;
        (node.a, node.b) = (test, value);
        self.tree.add(node)
    }

    fn is_open_arrow(&self, id: u32) -> bool {
        self.tree.is(id, Shape::ArrowFunction) && !self.tree.get(id).has(flag::PARENTHESIZED)
    }

    fn is_optional_parameter(&mut self) -> bool {
        self.has_types
            && self.peek(|p| {
                matches!(
                    p.kind(),
                    Kind::Colon | Kind::Comma | Kind::CloseParen | Kind::Assign
                )
            })
    }

    fn yielded(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let ends = matches!(
            self.kind(),
            Kind::CloseParen
                | Kind::CloseBracket
                | Kind::CloseBrace
                | Kind::Semicolon
                | Kind::Comma
                | Kind::Colon
                | Kind::End
        );
        let is_star = self.is(Kind::Star) && !self.after_newline();
        if is_star {
            self.bump();
        }
        let value = if !is_star && (ends || self.after_newline()) || self.is_word(Word::In) {
            NONE
        } else {
            self.assignment()
        };
        let mut node = self.node(Shape::Yield, start);
        node.a = value;
        node.flags |= if is_star { flag::GENERATOR } else { 0 };
        self.tree.add(node)
    }

    fn conditional(&mut self, start: u32, test: u32) -> u32 {
        self.bump();
        let no_in = std::mem::replace(&mut self.no_in, false);
        let in_consequent = std::mem::replace(&mut self.in_consequent, true);
        let consequent = self.assignment();
        self.no_in = no_in;
        self.in_consequent = in_consequent;
        self.expect(Kind::Colon);
        let alternate = self.assignment();
        let mut node = self.node(Shape::Conditional, start);
        (node.a, node.b, node.c) = (test, consequent, alternate);
        self.tree.add(node)
    }

    fn binary_operator(&mut self) -> Kind {
        match self.kind() {
            Kind::Greater => {
                self.lexer.reread_greater();
                self.kind()
            }
            Kind::Word => match self.word() {
                Word::In if !self.no_in => Kind::In,
                Word::Instanceof => Kind::Instanceof,
                Word::As if self.has_types && !self.after_newline() => Kind::As,
                Word::Satisfies if self.has_types && !self.after_newline() => Kind::Satisfies,
                _ => Kind::End,
            },
            kind => kind,
        }
    }

    pub(super) fn binary(&mut self, minimum: u8) -> u32 {
        let start = self.start();
        let mut left = self.unary();
        if self.is_open_arrow(left) {
            return left;
        }
        let mut casts = 0;
        loop {
            let op = self.binary_operator();
            let precedence = op.precedence();
            if precedence <= minimum {
                return left;
            }
            self.bump();
            if matches!(op, Kind::As | Kind::Satisfies) {
                casts += 1;
                self.limit_links(casts);
                let annotation = self.type_();
                let mut node = self.node(Shape::Cast, start);
                node.op = op;
                (node.a, node.b) = (left, annotation);
                left = self.tree.add(node);
                continue;
            }
            let is_right_associative = op == Kind::Power;
            let right = if is_right_associative {
                self.nested(|p| p.binary(precedence - 1))
            } else {
                self.binary(precedence)
            };
            let mut node = self.node(Shape::Binary, start);
            node.op = op;
            (node.a, node.b) = (left, right);
            left = self.tree.add(node);
        }
    }

    pub(super) fn unary(&mut self) -> u32 {
        let start = self.start();
        let kind = self.kind();
        let op = match kind {
            Kind::Not | Kind::Tilde | Kind::Plus | Kind::Minus => kind,
            Kind::Increment | Kind::Decrement => {
                self.bump();
                let operand = self.nested(Self::unary);
                let mut node = self.node(Shape::Update, start);
                node.op = kind;
                node.flags = flag::PREFIX;
                node.a = operand;
                return self.tree.add(node);
            }
            Kind::Word => match self.word() {
                Word::Typeof => Kind::Typeof,
                Word::Void => Kind::Void,
                Word::Delete => Kind::Delete,
                Word::Await => return self.awaited(),
                _ => return self.postfix(),
            },
            Kind::Less if !self.has_jsx => return self.nested(Self::arrow_or_assertion),
            _ => return self.postfix(),
        };
        self.bump();
        let operand = self.nested(Self::unary);
        let mut node = self.node(Shape::Unary, start);
        node.op = op;
        node.a = operand;
        self.tree.add(node)
    }

    fn awaited(&mut self) -> u32 {
        let is_operator = self.peek(|p| {
            let is_start = matches!(
                p.kind(),
                Kind::Word
                    | Kind::Private
                    | Kind::Number
                    | Kind::String
                    | Kind::Template
                    | Kind::OpenParen
                    | Kind::OpenBracket
                    | Kind::OpenBrace
                    | Kind::Slash
                    | Kind::SlashAssign
                    | Kind::Less
                    | Kind::At
                    | Kind::Not
                    | Kind::Tilde
                    | Kind::Plus
                    | Kind::Minus
                    | Kind::Increment
                    | Kind::Decrement
            );
            is_start && !matches!(p.word(), Word::In | Word::Instanceof | Word::Of)
        });
        if !is_operator {
            return self.postfix();
        }
        let start = self.start();
        self.bump();
        let operand = self.nested(Self::unary);
        let mut node = self.node(Shape::Await, start);
        node.a = operand;
        self.tree.add(node)
    }

    fn postfix(&mut self) -> u32 {
        let start = self.start();
        let operand = self.left_hand_side();
        if !matches!(self.kind(), Kind::Increment | Kind::Decrement) || self.after_newline() {
            return operand;
        }
        let op = self.kind();
        self.bump();
        let mut node = self.node(Shape::Update, start);
        node.op = op;
        node.a = operand;
        self.tree.add(node)
    }

    pub(super) fn left_hand_side(&mut self) -> u32 {
        let start = self.start();
        let first = self.primary();
        if self.is_open_arrow(first) {
            return first;
        }
        self.suffixes(start, first, true)
    }

    fn after_type_arguments(
        &mut self,
        start: u32,
        left: u32,
        types: u32,
        allows_call: bool,
        is_optional: bool,
    ) -> u32 {
        match self.kind() {
            Kind::OpenParen if allows_call => self.call(start, left, types),
            Kind::Template => self.tagged(start, left, types),
            _ if is_optional => {
                self.fail("a call is missing after these type arguments");
                NONE
            }
            _ => {
                let mut node = self.node(Shape::Instantiation, start);
                (node.a, node.b) = (left, types);
                self.tree.add(node)
            }
        }
    }

    fn suffixes(&mut self, start: u32, first: u32, allows_call: bool) -> u32 {
        let mut left = first;
        loop {
            let is_optional = self.is(Kind::OptionalChain);
            if is_optional && !allows_call {
                return left;
            }
            if is_optional {
                self.bump();
            }
            let cuts = self.cuts_chain(left);
            let kind = self.kind();
            let id = match kind {
                Kind::OpenBracket => {
                    self.bump();
                    let index = self.enclosed(Self::expression);
                    self.expect(Kind::CloseBracket);
                    let mut node = self.node(Shape::Index, start);
                    (node.a, node.b) = (left, index);
                    self.tree.add(node)
                }
                Kind::OpenParen if allows_call => self.call(start, left, NONE),
                Kind::Template => self.tagged(start, left, NONE),
                Kind::Less | Kind::ShiftLeft if self.has_types => {
                    let Some(types) = self.guess(Self::type_arguments_in_expression) else {
                        return left;
                    };
                    self.after_type_arguments(start, left, types, allows_call, is_optional)
                }
                Kind::Not if self.has_types && !self.after_newline() && !is_optional => {
                    self.bump();
                    let mut node = self.node(Shape::NonNull, start);
                    node.a = left;
                    self.tree.add(node)
                }
                Kind::Dot | Kind::Word | Kind::Private if is_optional != (kind == Kind::Dot) => {
                    self.eat(Kind::Dot);
                    let property = if self.is(Kind::Private) {
                        self.leaf(Shape::Private)
                    } else {
                        self.name()
                    };
                    let mut node = self.node(Shape::Member, start);
                    (node.a, node.b) = (left, property);
                    self.tree.add(node)
                }
                _ if is_optional => {
                    self.fail("nothing follows this `?.`");
                    return NONE;
                }
                _ => return left,
            };
            let optional = if is_optional { flag::OPTIONAL } else { 0 };
            self.flag(id, optional | if cuts { flag::CUT_CHAIN } else { 0 });
            left = id;
        }
    }

    fn cuts_chain(&self, id: u32) -> bool {
        if id == NONE || !self.tree.get(id).has(flag::PARENTHESIZED) {
            return false;
        }
        self.has_optional_link(id)
    }

    fn has_optional_link(&self, id: u32) -> bool {
        let mut at = id;
        while let Some(node) = self.tree.nodes.get(at as usize) {
            let is_link = matches!(
                node.kind,
                Shape::Member | Shape::Index | Shape::Call | Shape::NonNull
            );
            if !is_link || at != id && node.has(flag::PARENTHESIZED) {
                return false;
            }
            if node.has(flag::OPTIONAL) {
                return true;
            }
            at = node.a;
        }
        false
    }

    fn type_arguments_in_expression(&mut self) -> Option<u32> {
        let types = self.type_arguments();
        let follows = match self.kind() {
            Kind::OpenParen | Kind::Template => true,
            Kind::Less | Kind::Greater | Kind::Plus | Kind::Minus => false,
            Kind::Word => {
                self.after_newline()
                    || matches!(
                        self.word(),
                        Word::In | Word::Instanceof | Word::As | Word::Satisfies
                    )
            }
            Kind::Number
            | Kind::String
            | Kind::Private
            | Kind::OpenBracket
            | Kind::OpenBrace
            | Kind::Not
            | Kind::Tilde
            | Kind::Increment
            | Kind::Decrement
            | Kind::Slash
            | Kind::SlashAssign
            | Kind::At => self.after_newline(),
            _ => true,
        };
        follows.then_some(types)
    }

    fn call(&mut self, start: u32, callee: u32, types: u32) -> u32 {
        let arguments = self.arguments();
        let mut node = self.node(Shape::Call, start);
        (node.a, node.b, node.c) = (callee, types, arguments);
        self.tree.add(node)
    }

    fn tagged(&mut self, start: u32, tag: u32, types: u32) -> u32 {
        let template = self.template(Self::expression);
        let mut node = self.node(Shape::Tagged, start);
        (node.a, node.b, node.c) = (tag, types, template);
        self.tree.add(node)
    }

    pub(super) fn arguments(&mut self) -> u32 {
        let start = self.start();
        self.expect(Kind::OpenParen);
        let first = self.items(Kind::CloseParen, |p| p.enclosed(Self::spread_or_assignment));
        let mut node = self.node(Shape::Arguments, start);
        node.a = first;
        self.tree.add(node)
    }

    pub(super) fn spread_or_assignment(&mut self) -> u32 {
        let start = self.start();
        if !self.eat(Kind::Ellipsis) {
            return self.assignment();
        }
        let value = self.assignment();
        let mut node = self.node(Shape::Spread, start);
        node.a = value;
        self.tree.add(node)
    }

    /// Takes the type arguments off an expression that ends with them.
    pub(super) fn split_type_arguments(&self, id: u32) -> (u32, u32) {
        match self.tree.nodes.get(id as usize) {
            Some(node) if node.kind == Shape::Instantiation && !node.has(flag::PARENTHESIZED) => {
                (node.a, node.b)
            }
            _ => (id, NONE),
        }
    }

    pub(super) fn construct(&mut self) -> u32 {
        let start = self.start();
        if self.peek(|p| p.is(Kind::Dot)) {
            return self.leaf(Shape::Name);
        }
        self.bump();
        let callee_start = self.start();
        let first = self.primary();
        let callee = self.suffixes(callee_start, first, false);
        let (callee, types) = self.split_type_arguments(callee);
        let arguments = if self.is(Kind::OpenParen) {
            self.arguments()
        } else {
            let node = self.node(Shape::Arguments, self.lexer.previous_end);
            self.tree.add(node)
        };
        let mut node = self.node(Shape::New, start);
        (node.a, node.b, node.c) = (callee, types, arguments);
        self.tree.add(node)
    }
}
