use super::{
    super::{
        node::{Kind, NONE, Node, flag},
        token::Kind as Token,
    },
    Writer,
};

/// Whether a chain of operators reads the same without parentheses around its left side.
pub(super) fn should_flatten(parent: Token, child: Token) -> bool {
    let precedence = parent.precedence();
    if precedence != child.precedence() || parent == Token::Power || parent.is_equality() {
        return false;
    }
    let mixes = parent != child && (parent.is_multiplicative() || parent.is_shift());
    !mixes && !(parent.is_shift() && child.is_shift())
}

impl Writer<'_> {
    pub(super) fn needs_parentheses(&self, id: u32, node: &Node) -> bool {
        if id == self.wrapped_head {
            return true;
        }
        let is_leaf = matches!(
            node.kind,
            Kind::Name | Kind::String | Kind::TypeName | Kind::Signature
        );
        if is_leaf {
            return false;
        }
        self.path
            .last()
            .is_some_and(|&parent| self.needs_parentheses_in(id, node, parent))
    }

    fn needs_parentheses_in(&self, id: u32, node: &Node, parent_id: u32) -> bool {
        let parent = self.tree.get(parent_id);
        if parent.kind == Kind::Parenthesized {
            return node.kind == Kind::Sequence;
        }
        let is_first = parent.a == id;
        if is_first && parent.has(flag::CUT_CHAIN) {
            return true;
        }
        let is_object = is_first
            && matches!(
                parent.kind,
                Kind::Member | Kind::Index | Kind::NonNull | Kind::Instantiation | Kind::Tagged
            );
        let is_callee = is_first && matches!(parent.kind, Kind::Call | Kind::New);
        let is_operand = is_object
            || matches!(
                parent.kind,
                Kind::Unary | Kind::Update | Kind::Await | Kind::Binary
            )
            || is_first && parent.kind == Kind::Cast
            || !is_first && parent.kind == Kind::TypeAssertion;
        let is_test = is_first && parent.kind == Kind::Conditional;
        let is_superclass = is_first && parent.kind == Kind::Heritage;
        if parent.kind == Kind::Decorator {
            return !self.is_simple_decorator(id);
        }
        match node.kind {
            Kind::Sequence => {
                self.is_default_export()
                    || !matches!(parent.kind, Kind::ExpressionStatement | Kind::For)
            }
            Kind::Assignment => match parent.kind {
                Kind::For => parent.b == id,
                Kind::ExpressionStatement | Kind::Assignment => false,
                Kind::Sequence => !self
                    .path
                    .iter()
                    .rev()
                    .nth(1)
                    .is_some_and(|&outer| self.is(outer, Kind::For)),
                Kind::Property => !self.is_pattern_above(1),
                Kind::Array => !self.is_pattern_above(0),
                _ => true,
            },
            Kind::Yield | Kind::Await => {
                let is_await = node.kind == Kind::Await && parent.kind == Kind::Await;
                let is_spread = parent.kind == Kind::Spread;
                is_operand && !is_await || is_callee || is_test || is_superclass || is_spread
            }
            Kind::Conditional => {
                let is_spread = parent.kind == Kind::Spread;
                is_operand || is_callee || is_test || is_superclass || is_spread
            }
            Kind::ArrowFunction => is_operand || is_callee || is_test || is_superclass,
            Kind::Function => is_callee || is_first && parent.kind == Kind::Tagged,
            Kind::Class => node.e != NONE && !node.has(flag::STATEMENT),
            Kind::Binary | Kind::Cast | Kind::TypeAssertion => {
                self.operator_needs_parentheses(node, parent, id)
                    || node.kind == Kind::TypeAssertion && self.is_default_export()
                    || node.op == Token::In && self.is_in_for_initializer(id)
            }
            Kind::Unary => {
                is_object
                    || is_callee
                    || is_superclass
                    || parent.kind == Kind::Unary
                        && parent.op == node.op
                        && matches!(node.op, Token::Plus | Token::Minus)
                    || is_first && parent.kind == Kind::Binary && parent.op == Token::Power
            }
            Kind::Update => {
                let clashes = match node.op {
                    Token::Increment => parent.op == Token::Plus,
                    _ => parent.op == Token::Minus,
                };
                is_object
                    || is_callee
                    || is_superclass
                    || node.has(flag::PREFIX) && parent.kind == Kind::Unary && clashes
                    || is_first && parent.kind == Kind::Binary && parent.op == Token::Power
            }
            Kind::Number => is_first && parent.kind == Kind::Member,
            Kind::Object | Kind::New | Kind::Tagged if is_superclass => true,
            Kind::Call | Kind::Member | Kind::Index | Kind::NonNull | Kind::Tagged => {
                is_first && parent.kind == Kind::New && self.contains_call(id)
            }
            _ => self.type_needs_parentheses(id, node, parent),
        }
    }

    fn is_default_export(&self) -> bool {
        self.path
            .iter()
            .rev()
            .nth(1)
            .is_some_and(|&id| self.is(id, Kind::ExportDefault))
    }

    fn operator_needs_parentheses(&self, node: &Node, parent: &Node, id: u32) -> bool {
        let is_first = parent.a == id;
        let is_cast = node.kind == Kind::Cast;
        match parent.kind {
            Kind::Cast => is_first && !is_cast,
            Kind::Conditional => is_cast || node.op == Token::Coalesce,
            Kind::Call
            | Kind::New
            | Kind::Heritage
            | Kind::Member
            | Kind::Index
            | Kind::Instantiation
            | Kind::Tagged => is_first,
            Kind::Unary
            | Kind::Update
            | Kind::Await
            | Kind::Spread
            | Kind::NonNull
            | Kind::TypeAssertion => true,
            Kind::Assignment => is_first,
            Kind::Binary => {
                if node.kind == Kind::TypeAssertion {
                    return is_first && parent.op == Token::Power;
                }
                if is_cast {
                    return true;
                }
                let (outer, inner) = (parent.op.precedence(), node.op.precedence());
                if outer == 1 && inner <= 3 && parent.op != node.op {
                    return true;
                }
                if parent.op.is_logical() && node.op.is_logical() {
                    return parent.op != node.op;
                }
                outer > inner
                    || outer == inner && (!is_first || !should_flatten(parent.op, node.op))
                    || node.op == Token::Percent && matches!(parent.op, Token::Plus | Token::Minus)
                    || parent.op.is_bitwise()
            }
            _ => false,
        }
    }

    pub(super) fn type_needs_parentheses(&self, id: u32, node: &Node, parent: &Node) -> bool {
        let is_first = parent.a == id;
        let is_element = matches!(parent.kind, Kind::ArrayType | Kind::OptionalType)
            || is_first && matches!(parent.kind, Kind::IndexedType | Kind::TypeOperator);
        let is_member = matches!(parent.kind, Kind::Union | Kind::Intersection);
        let is_checked = parent.kind == Kind::ConditionalType && (is_first || parent.b == id);
        match node.kind {
            Kind::FunctionType => {
                is_element
                    || is_member
                    || is_first && parent.kind == Kind::ConditionalType
                    || parent.kind == Kind::ArrowFunction
            }
            Kind::ConditionalType => is_element || is_member || is_checked,
            Kind::Union => is_element || is_member,
            Kind::Intersection => is_element || parent.kind == Kind::Union,
            Kind::Infer | Kind::TypeOperator => {
                is_element && parent.kind != Kind::TypeOperator
                    || node.kind == Kind::Infer && node.b != NONE && is_member
            }
            Kind::TypeQuery => {
                parent.kind == Kind::ArrayType || is_first && parent.kind == Kind::IndexedType
            }
            _ => false,
        }
    }

    fn is_in_for_initializer(&self, id: u32) -> bool {
        let mut inner = id;
        for &outer in self.path.iter().rev() {
            let node = self.tree.get(outer);
            match node.kind {
                Kind::For => return node.a == inner,
                Kind::ForIn | Kind::ForOf => return node.a == inner,
                Kind::Block => return false,
                _ => inner = outer,
            }
        }
        false
    }

    fn contains_call(&self, id: u32) -> bool {
        let mut at = id;
        while let Some(node) = self.tree.nodes.get(at as usize) {
            match node.kind {
                Kind::Call => return true,
                Kind::Member | Kind::Index | Kind::NonNull | Kind::Tagged => {
                    if node.has(flag::OPTIONAL) {
                        return true;
                    }
                    at = node.a;
                }
                _ => return false,
            }
        }
        false
    }

    fn is_simple_decorator(&self, id: u32) -> bool {
        let mut at = id;
        if self.is(at, Kind::Call) {
            at = self.tree.get(at).a;
        }
        while self.is(at, Kind::Member) {
            at = self.tree.get(at).a;
        }
        self.is(at, Kind::Name)
    }

    /// The first piece of an expression, unless parentheses already come before it.
    pub(super) fn leftmost(&self, id: u32) -> u32 {
        let mut at = id;
        while let Some(first) = self.first_piece(at) {
            let child = self.tree.get(first);
            let is_wrapped = !matches!(child.kind, Kind::Function | Kind::Class)
                && self.needs_parentheses_in(first, child, at);
            if is_wrapped {
                return NONE;
            }
            if child.kind == Kind::Object && self.is(at, Kind::Assignment) {
                return at;
            }
            at = first;
        }
        at
    }

    /// Where the first piece of an expression starts, past any parentheses.
    pub(super) fn first_piece_start(&self, id: u32) -> u32 {
        let mut at = id;
        while let Some(first) = self.first_piece(at) {
            at = first;
        }
        self.tree.get(at).start
    }

    /// The part that an expression starts with.
    fn first_piece(&self, id: u32) -> Option<u32> {
        let node = self.tree.get(id);
        let has_piece = match node.kind {
            Kind::Update => !node.has(flag::PREFIX),
            Kind::Binary
            | Kind::Assignment
            | Kind::Cast
            | Kind::Member
            | Kind::Index
            | Kind::Call
            | Kind::NonNull
            | Kind::Tagged
            | Kind::Instantiation
            | Kind::Conditional
            | Kind::Sequence => true,
            _ => false,
        };
        (has_piece && node.a != NONE).then_some(node.a)
    }
}
