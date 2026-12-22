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
            let is_plain = matches!(part.kind, Kind::Name | Kind::Member | Kind::TypeName);
            let has_newline = w.has_newline(previous, part.start) || w.has_newline(part.start, next);
            let has_comment = w.has_comment_in(previous, next);
            w.word("${");
            if has_newline && (!is_plain || has_comment) {
                w.group(Group::Fits, |w| {
                    w.bracketed(When::ALWAYS, |w| {
                        w.node(item);
                        w.trailing_last(part.end, next - 1);
                    });
                });
            } else {
                w.doc.unlimited();
                w.group(Group::Fits, |w| w.node(item));
                w.trailing_last(part.end, next - 1);
                w.doc.limited();
            }
            w.doc.boundary();
            w.word("}");
        });
        self.word("`");
    }
}
