use super::tree::{Id, Node, Tree};

impl Tree {
    /// Adds the nodes right below `id` to `out`, in the order of the source.
    pub fn children(&self, id: Id, out: &mut Vec<Id>) {
        match self.node(id) {
            Node::Name | Node::Literal | Node::Empty { .. } | Node::Branch(_) => {}
            Node::Import { .. } => {}
            Node::Binary { left, right, .. } => out.extend([left, right]),
            Node::Pair { key, value, .. } | Node::Map { key, value } => out.extend([key, value]),
            Node::Star(inner)
            | Node::Unary(inner)
            | Node::Parentheses(inner)
            | Node::Declaration(inner)
            | Node::Expression(inner)
            | Node::Go(inner)
            | Node::Defer(inner)
            | Node::Select(inner)
            | Node::Channel { value: inner, .. }
            | Node::Labeled {
                statement: inner, ..
            }
            | Node::Step { target: inner, .. }
            | Node::Selector { target: inner, .. } => out.push(inner),
            Node::Function { signature, body } => out.extend([signature, body]),
            Node::Assertion {
                target, asserted, ..
            } => {
                out.push(target);
                out.extend(asserted);
            }
            Node::Index {
                target, arguments, ..
            } => {
                out.push(target);
                out.extend(self.items(arguments));
            }
            Node::Slice {
                target,
                low,
                high,
                max,
                ..
            } => {
                out.push(target);
                out.extend([low, high, max].into_iter().flatten());
            }
            Node::Call {
                function,
                arguments,
                ..
            } => {
                out.push(function);
                out.extend(self.items(arguments));
            }
            Node::Composite { of, elements, .. } => {
                out.extend(of);
                out.extend(self.items(elements));
            }
            Node::Ellipsis(of) => out.extend(of),
            Node::Array { length, element } => {
                out.extend(length);
                out.push(element);
            }
            Node::Struct { fields, .. }
            | Node::Interface { fields, .. }
            | Node::Parameters { fields, .. } => out.extend(self.items(fields)),
            Node::Signature {
                generics,
                parameters,
                results,
            } => {
                out.extend(generics);
                out.push(parameters);
                out.extend(results);
            }
            Node::Field { names, of, .. } => {
                out.extend(self.items(names));
                out.push(of);
            }
            Node::Send { channel, value, .. } => out.extend([channel, value]),
            Node::Assign { left, right, .. } => {
                out.extend(self.items(left));
                out.extend(self.items(right));
            }
            Node::Return(list) | Node::Block(list) | Node::Group { specs: list, .. } => {
                out.extend(self.items(list));
            }
            Node::Values {
                names, of, values, ..
            } => {
                out.extend(self.items(names));
                out.extend(of);
                out.extend(self.items(values));
            }
            Node::Type { generics, of, .. } => {
                out.extend(generics);
                out.push(of);
            }
            Node::Method {
                receiver,
                signature,
                body,
                ..
            } => {
                out.extend(receiver);
                out.push(signature);
                out.extend(body);
            }
            _ => self.compound_children(id, out),
        }
    }

    fn compound_children(&self, id: Id, out: &mut Vec<Id>) {
        match self.node(id) {
            Node::If {
                setup,
                condition,
                body,
                otherwise,
            } => {
                out.extend(setup);
                out.extend([condition, body]);
                out.extend(otherwise);
            }
            Node::Case { values, body, .. } => {
                out.extend(self.items(values));
                out.extend(self.items(body));
            }
            Node::Communication {
                statement, body, ..
            } => {
                out.extend(statement);
                out.extend(self.items(body));
            }
            Node::Switch { setup, tag, body } => {
                out.extend(setup);
                out.extend(tag);
                out.push(body);
            }
            Node::TypeSwitch { setup, guard, body } => {
                out.extend(setup);
                out.extend([guard, body]);
            }
            Node::For {
                setup,
                condition,
                step,
                body,
            } => {
                out.extend([setup, condition, step].into_iter().flatten());
                out.push(body);
            }
            Node::Range {
                key,
                value,
                subject,
                body,
                ..
            } => {
                out.extend([key, value].into_iter().flatten());
                out.extend([subject, body]);
            }
            _ => {}
        }
    }
}
