use super::{
    super::{
        layout::{Group, When},
        node::{Kind, Node},
    },
    Writer,
};

impl Writer<'_> {
    pub(super) fn template(&mut self, node: &Node) {
        self.word("`");
        self.list(node.a, |w, item, part| {
            if part.kind == Kind::TemplateText {
                return w.doc.long_text(w.source, part.start, part.end);
            }
            let previous = w.source[..part.start as usize].trim_ascii_end().len() as u32;
            let next = w.get(part.next).start;
            let has_newline =
                w.has_newline(previous, part.start) || w.has_newline(part.start, next);
            w.word("${");
            let is_wrapped = has_newline
                && (w.has_comment_in(previous, next)
                    || matches!(
                        part.kind,
                        Kind::Member
                            | Kind::Index
                            | Kind::Conditional
                            | Kind::Sequence
                            | Kind::Cast
                            | Kind::Binary
                    ));
            if is_wrapped {
                w.group(Group::Fits, |w| {
                    w.bracketed(When::ALWAYS, |w| {
                        w.node(item);
                        w.trailing_last(part.end, next - 1);
                    });
                });
            } else if has_newline && part.kind != Kind::TypeAssertion {
                w.node(item);
            } else {
                w.doc.unlimited();
                w.group(Group::Whole, |w| w.node(item));
                w.trailing_last(part.end, next - 1);
                w.doc.limited();
            }
            w.doc.boundary();
            w.word("}");
        });
        self.word("`");
    }
}
