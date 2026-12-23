use xfmt_format::go::{Id, Kind, Node};

use super::Check;

const MOST_PIECES: usize = 64;

/// A part of a text that is put together while the program runs.
pub(super) enum Piece<'a> {
    Text(&'a str),
    /// A value, and the verb that writes it.
    Value(Id, Option<char>),
}

impl<'a> Check<'a> {
    /// Returns the pieces of `"a" + b` or `fmt.Sprintf("a%s", b)`, looking up a name in the lines
    /// above.
    pub(super) fn built_text(&self, id: Id) -> Option<Vec<Piece<'a>>> {
        let mut id = self.tree().bare(id);
        if let Some(name) = self.name(id) {
            id = *self.values.get(name)?;
        }
        if let Some(call) = self.call(id)
            && call.is("fmt", "Sprintf")
        {
            let (&format, values) = call.arguments.split_first()?;
            return Some(self.formatted(self.string(format)?, values));
        }
        let mut pieces = Vec::new();
        while let Node::Binary {
            left,
            operator,
            right,
            ..
        } = self.tree().node(id)
        {
            if self.kind(operator) != Kind::Plus || pieces.len() > MOST_PIECES {
                return None;
            }
            pieces.push(self.piece(right));
            id = left;
        }
        if pieces.is_empty() {
            return None;
        }
        pieces.push(self.piece(id));
        pieces.reverse();
        Some(pieces)
    }

    fn piece(&self, id: Id) -> Piece<'a> {
        match self.string(id) {
            Some(text) => Piece::Text(text),
            None => Piece::Value(id, None),
        }
    }

    fn formatted(&self, format: &'a str, values: &[Id]) -> Vec<Piece<'a>> {
        let mut pieces = Vec::new();
        let mut values = values.iter();
        let mut start = 0;
        let mut from = 0;
        while let Some(at) = format[from..].find('%').map(|at| at + from) {
            let flags = format[at + 1..]
                .find(|letter: char| !(letter.is_ascii_digit() || "+-# .[]".contains(letter)));
            let Some(verb) = flags.map(|flags| at + 1 + flags) else {
                break;
            };
            let letter = format[verb..].chars().next().unwrap_or('%');
            from = verb + letter.len_utf8();
            if letter == '%' {
                continue;
            }
            pieces.push(Piece::Text(&format[start..at]));
            if let Some(&value) = values.next() {
                pieces.push(Piece::Value(value, Some(letter)));
            }
            start = from;
        }
        pieces.push(Piece::Text(&format[start..]));
        pieces
    }

    /// Whether a value in a text could be anything, and not a number, a constant or something that
    /// was made safe.
    pub(super) fn is_open(&self, value: Id, verb: Option<char>) -> bool {
        if matches!(
            verb,
            Some('d' | 'f' | 'g' | 'e' | 't' | 'x' | 'X' | 'b' | 'o' | 'c' | 'U' | 'q' | 'T')
        ) {
            return false;
        }
        let mut value = self.tree().bare(value);
        if let Some(name) = self.name(value) {
            if self.names.is_constant(name) {
                return false;
            }
            let Some(&set) = self.values.get(name) else {
                return true;
            };
            value = self.tree().bare(set);
        }
        match self.tree().node(value) {
            Node::Literal => false,
            Node::Call { .. } => self.call(value).is_none_or(|call| {
                let name = call.name.to_ascii_lowercase();
                let makes_safe = ["quote", "escape", "sanit", "encode", "ident"];
                let is_number = matches!(call.package, "strconv")
                    || matches!(name.as_str(), "len" | "int" | "int64" | "uint64");
                !is_number && !makes_safe.iter().any(|part| name.contains(part))
            }),
            _ => true,
        }
    }
}
