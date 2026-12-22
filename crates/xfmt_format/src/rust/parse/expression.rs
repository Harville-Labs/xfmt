use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, Id, NONE, SPLIT, Shape, TRAILING, UNBRACED},
    },
    LastComma, Mark, Parsed, Parser, flat_if,
    operator::{ASSIGN, CAST, COMPARE, OR, Operator, RANGE},
};

/// The widest list of arguments, array or chain that stays on one line.
pub(in super::super) const LIST_WIDTH: usize = 60;

impl Parser<'_> {
    pub(super) fn expression(&mut self) -> Parsed {
        self.enter()?;
        let node = self.operation(ASSIGN)?;
        self.leave();
        Ok(node)
    }

    /// Reads an expression where a struct literal is allowed again.
    pub(super) fn enclosed(&mut self) -> Parsed {
        let outer = std::mem::replace(&mut self.allows_struct, true);
        let node = self.expression()?;
        self.allows_struct = outer;
        Ok(node)
    }

    /// Reads an expression that a block follows, so `{` cannot start a struct literal.
    pub(super) fn before_block(&mut self) -> Parsed {
        let outer = std::mem::replace(&mut self.allows_struct, false);
        let node = self.expression()?;
        self.allows_struct = outer;
        Ok(node)
    }

    fn operation(&mut self, level: u8) -> Parsed {
        let left = if matches!(self.kind(), Kind::DotDot | Kind::DotDotEq) {
            let mark = self.mark();
            self.range(mark)?
        } else {
            self.unary()?
        };
        self.operation_after(left, level)
    }

    pub(super) fn operation_after(&mut self, mut left: Id, level: u8) -> Parsed {
        while let Some(operator) = self.operator() {
            if operator.level < level {
                break;
            }
            let mark = self.mark_at(left);
            left = match operator.level {
                ASSIGN => {
                    let op = self.at as u32;
                    self.gap();
                    self.bump_operator(operator);
                    self.gap();
                    self.enter()?;
                    let right = self.operation(ASSIGN)?;
                    self.leave();
                    self.waiting.push(right);
                    self.close(mark, Shape::Assign, FLAT, op)
                }
                RANGE => self.range(mark)?,
                CAST => {
                    let op = self.at as u32;
                    self.gap();
                    self.bump();
                    self.gap();
                    let target = self.type_without_bounds()?;
                    self.waiting.push(target);
                    self.close(mark, Shape::Cast, FLAT, op)
                }
                _ => self.run_of(mark, operator)?,
            };
        }
        Ok(left)
    }

    fn range(&mut self, mark: Mark) -> Parsed {
        let op = self.at as u32;
        let ends_in_dot = self.at > 0 && {
            let last = self.tokens[self.at - 1];
            last.kind == Kind::Number && last.text(self.source).ends_with(b".")
        };
        if ends_in_dot && self.waiting.len() > mark.waiting {
            self.gap();
        }
        self.bump();
        if self.can_start_expression() {
            let right = self.operation(OR)?;
            self.waiting.push(right);
        }
        if self.operator().is_some_and(|next| next.level == RANGE) {
            return self.unexpected();
        }
        let has_left = self.waiting.len() > mark.waiting
            && self.tree.node(self.waiting[mark.waiting]).first < op;
        Ok(self.close(
            mark,
            Shape::Range,
            FLAT | if has_left { EXTRA } else { 0 },
            op,
        ))
    }

    fn run_of(&mut self, mark: Mark, operator: Operator) -> Parsed {
        let mut has_let = false;
        loop {
            self.gap();
            self.bump_operator(operator);
            self.gap();
            let right = self.operation(operator.level + 1)?;
            has_let |= self.tree.node(right).shape == Shape::Let;
            self.waiting.push(right);
            if self.operator() != Some(operator) || operator.level == COMPARE {
                break;
            }
        }
        let first = self.waiting[mark.waiting];
        has_let |= self.tree.node(first).shape == Shape::Let;
        let is_short = self.waiting.len() - mark.waiting == 2 && self.is_plain_name(first);
        let fits = !has_let || is_short;
        Ok(self.close(mark, Shape::Binary, flat_if(fits), NONE))
    }

    /// Whether the condition is a name or a boolean, with nothing but `!`, `&`, `*`, `?` and
    /// parentheses around it.
    fn is_plain_name(&self, id: Id) -> bool {
        let node = self.tree.node(id);
        let first = self.tokens[node.first as usize].kind;
        match node.shape {
            Shape::Path => node.end - node.first == 1,
            Shape::Literal => first == Kind::Boolean,
            Shape::Paren => self.is_plain_name(self.tree.kids(id)[0]),
            Shape::Prefix if !first.is_word() => self.is_plain_name(self.tree.kids(id)[0]),
            Shape::Chain => {
                self.tree.kids(id).len() == 1 && self.is_plain_name(self.tree.kids(id)[0])
            }
            _ => false,
        }
    }

    fn unary(&mut self) -> Parsed {
        let mut mark = self.mark();
        match self.kind() {
            Kind::Pound | Kind::OuterDoc => {
                self.outer_attributes()?;
                self.space = false;
                self.enter()?;
                let node = self.unary()?;
                self.leave();
                self.tree.nodes[node as usize].first = mark.first;
                self.tree.nodes[node as usize].flags &= !FLAT;
                return Ok(node);
            }
            Kind::Minus | Kind::Not | Kind::Star => self.bump(),
            Kind::And | Kind::AndAnd => self.reference(),
            Kind::Return | Kind::Break => {
                let is_break = self.is(Kind::Break);
                self.bump();
                if is_break && self.is(Kind::Lifetime) {
                    self.gap();
                    self.bump();
                }
                return self.jump(mark);
            }
            Kind::Name if self.starts_yield() => {
                self.bump();
                if self.is_name(b"yeet") {
                    self.gap();
                    self.bump();
                }
                return self.jump(mark);
            }
            Kind::Let => return self.let_condition(),
            _ if self.starts_closure() => return self.closure(),
            _ => {
                let node = self.atom()?;
                return self.postfix(node);
            }
        }
        self.enter()?;
        let node = self.unary()?;
        self.leave();
        self.waiting.push(node);
        mark.head = mark.first;
        Ok(self.close(mark, Shape::Prefix, FLAT, NONE))
    }

    fn starts_yield(&self) -> bool {
        let starts = |ahead: usize| {
            matches!(
                self.peek(ahead),
                Kind::Name
                    | Kind::Number
                    | Kind::Text
                    | Kind::SelfValue
                    | Kind::CloseBrace
                    | Kind::Semi
                    | Kind::Comma
                    | Kind::Character
                    | Kind::Boolean
            )
        };
        self.is_name(b"yield") && (starts(1) || self.peek(1) == Kind::OpenParen)
            || self.is_name(b"become") && starts(1)
            || self.is_name(b"do") && self.is_name_at(1, b"yeet")
    }

    fn jump(&mut self, mark: Mark) -> Parsed {
        if !self.can_start_expression() {
            return Ok(self.close(mark, Shape::Leaf, FLAT, NONE));
        }
        self.gap();
        self.enter()?;
        let value = self.operation(ASSIGN)?;
        self.leave();
        self.waiting.push(value);
        Ok(self.close(mark, Shape::Prefix, FLAT, NONE))
    }

    /// Reads `&`, `&&`, `&mut`, `&raw const` or `&pin mut`, and asks for a space after a word.
    pub(super) fn reference(&mut self) {
        self.bump();
        let is_qualifier = matches!(self.peek(1), Kind::Const | Kind::Mut);
        if is_qualifier && (self.is_name(b"raw") || self.is_name(b"pin")) {
            self.bump();
            self.gap();
            self.bump();
            self.gap();
        } else if self.eat(Kind::Mut) {
            self.gap();
        }
    }

    fn let_condition(&mut self) -> Parsed {
        let mark = self.mark();
        self.bump();
        self.gap();
        let pattern = self.pattern()?;
        self.waiting.push(pattern);
        self.gap();
        let op = self.at as u32;
        self.expect(Kind::Eq)?;
        self.gap();
        self.enter()?;
        let value = self.operation(COMPARE)?;
        self.leave();
        self.waiting.push(value);
        Ok(self.close(mark, Shape::Let, FLAT, op))
    }

    fn postfix(&mut self, mut left: Id) -> Parsed {
        loop {
            left = match self.kind() {
                Kind::OpenParen => {
                    let mark = self.mark_at(left);
                    let op = self.at as u32;
                    let flags = self.arguments()?;
                    self.close(mark, Shape::Call, flags, op)
                }
                Kind::OpenBracket => {
                    let mark = self.mark_at(left);
                    let op = self.at as u32;
                    self.bump();
                    let index = self.enclosed()?;
                    self.waiting.push(index);
                    self.expect(Kind::CloseBracket)?;
                    self.close(mark, Shape::Index, FLAT, op)
                }
                Kind::Dot | Kind::Question => self.chain(left)?,
                _ => return Ok(left),
            };
        }
    }

    pub(super) fn postfix_after(&mut self, left: Id) -> Parsed {
        self.postfix(left)
    }

    /// Reads `(a, b)` and leaves the arguments waiting. Returns the flags for the call.
    fn arguments(&mut self) -> Parsed<u8> {
        let open = self.at as u32;
        let waiting = self.waiting.len();
        self.bump();
        let last = self.last_comma(LastComma::Dropped);
        let has_comma = self.list(Kind::CloseParen, last, Self::enclosed)?;
        let width = self.width(open + 1, self.at as u32);
        let fits = self.fits_in_row(waiting, width);
        self.bump();
        let trailing = if has_comma { TRAILING } else { 0 };
        Ok(trailing | flat_if(fits))
    }

    /// Whether a list of arguments this wide stays on one line, wherever it is.
    pub(super) fn fits_in_row(&self, waiting: usize, width: usize) -> bool {
        width <= LIST_WIDTH
            || match self.waiting[waiting..] {
                [] => true,
                [only] => !self.tree.is_nested_call(self.tokens, only),
                _ => false,
            }
    }

    fn chain(&mut self, parent: Id) -> Parsed {
        let mark = self.mark_at(parent);
        let mut tries = self.tries();
        while self.is(Kind::Dot) {
            let item = self.mark();
            self.bump();
            let node = match self.kind() {
                Kind::Await => {
                    self.bump();
                    self.close(item, Shape::Await, FLAT, NONE)
                }
                Kind::Number => {
                    self.bump();
                    self.close(item, Shape::Field, FLAT, NONE)
                }
                Kind::Name => {
                    self.bump();
                    self.method_or_field(item)?
                }
                _ => return self.unexpected(),
            };
            self.waiting.push(node);
            tries = self.tries();
        }
        let items = self.waiting.len() - mark.waiting - 1;
        let width = self.width(mark.first, self.at as u32) + tries;
        Ok(self.close(
            mark,
            Shape::Chain,
            flat_if(items < 2 || width <= LIST_WIDTH),
            NONE,
        ))
    }

    fn tries(&mut self) -> usize {
        let start = self.at;
        while self.eat(Kind::Question) {}
        self.at - start
    }

    fn method_or_field(&mut self, mark: Mark) -> Parsed {
        let mut split = 0;
        if self.is(Kind::PathSep) {
            self.bump();
            let generics = self.generic_arguments()?;
            self.waiting.push(generics);
            split = SPLIT;
        }
        if !self.is(Kind::OpenParen) {
            if split != 0 {
                return self.unexpected();
            }
            return Ok(self.close(mark, Shape::Field, FLAT, NONE));
        }
        let op = self.at as u32;
        let flags = self.arguments()?;
        Ok(self.close(mark, Shape::Method, flags | split, op))
    }

    fn starts_closure(&self) -> bool {
        match self.kind() {
            Kind::Or | Kind::OrOr | Kind::Move => true,
            Kind::Static => true,
            Kind::Async | Kind::Const => {
                let next = if self.peek(1) == Kind::Move { 2 } else { 1 };
                matches!(self.peek(next), Kind::Or | Kind::OrOr)
                    || self.is(Kind::Const)
                        && matches!(self.peek(1), Kind::Async | Kind::Move | Kind::Static)
            }
            Kind::For => self.peek(1) == Kind::Lt,
            _ => false,
        }
    }

    fn closure(&mut self) -> Parsed {
        let mark = self.mark();
        if self.eat(Kind::For) {
            let binder = self.generic_parameters()?;
            self.waiting.push(binder);
            self.gap();
        }
        while matches!(
            self.kind(),
            Kind::Const | Kind::Static | Kind::Async | Kind::Move
        ) {
            self.bump();
            self.gap();
        }
        if !self.eat(Kind::OrOr) {
            self.expect(Kind::Or)?;
            self.list(Kind::Or, LastComma::Dropped, Self::closure_parameter)?;
            self.bump();
        }
        let op = self.at as u32 - 1;
        self.gap();
        if self.eat(Kind::Arrow) {
            self.gap();
            let output = self.type_without_bounds()?;
            self.waiting.push(output);
            self.gap();
            let body = self.block_expression()?;
            self.waiting.push(body);
            let closure = self.close(mark, Shape::Closure, FLAT | EXTRA, op);
            return self.postfix(closure);
        }
        self.enter()?;
        let body = self.operation(ASSIGN)?;
        self.leave();
        self.waiting.push(body);
        let mut flags = FLAT;
        if self.macro_depth == 0
            && let Some(inner) = self.unbraced(body)
        {
            flags |= UNBRACED;
            if self.is_block_forced(inner) {
                flags &= !FLAT;
            }
        }
        Ok(self.close(mark, Shape::Closure, flags, op))
    }

    fn closure_parameter(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        let pattern = self.pattern_without_alternatives()?;
        self.waiting.push(pattern);
        let mut op = NONE;
        if self.is(Kind::Colon) {
            op = self.at as u32;
            self.bump();
            self.gap();
            let kind = self.type_()?;
            self.waiting.push(kind);
        }
        Ok(self.close(mark, Shape::Parameter, FLAT, op))
    }

    /// Whether the expression, as the whole body of a closure, always gets braces.
    fn is_block_forced(&self, id: Id) -> bool {
        match self.tree.node(id).shape {
            Shape::If | Shape::While | Shape::For | Shape::Loop => true,
            Shape::Prefix | Shape::Cast => self.is_block_forced(self.tree.kids(id)[0]),
            Shape::Chain => {
                self.tree.kids(id).len() == 1 && self.is_block_forced(self.tree.kids(id)[0])
            }
            _ => false,
        }
    }
}
