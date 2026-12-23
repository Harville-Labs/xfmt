use xfmt_format::go::{Id, Node};

use super::Check;
use crate::Rule;

/// How many values a format takes, and whether it ends its verbs in a way that is easy to read.
fn count_verbs(format: &str) -> Option<usize> {
    let mut count = 0;
    let mut letters = format.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            continue;
        }
        while let Some(&flag) = letters.peek()
            && (flag.is_ascii_digit() || "+-# .".contains(flag))
        {
            letters.next();
        }
        match letters.next()? {
            '%' => {}
            verb if verb.is_ascii_alphabetic() => count += 1,
            _ => return None,
        }
    }
    Some(count)
}

impl Check<'_> {
    /// Reports a format with more or fewer verbs than values.
    pub(super) fn check_printing(&mut self, id: Id) {
        let Some(call) = self.call(id) else { return };
        let position = match (call.package, call.name) {
            ("fmt", "Printf" | "Sprintf" | "Errorf") | ("log", "Printf" | "Fatalf" | "Panicf") => 0,
            ("fmt", "Fprintf") => 1,
            _ => return,
        };
        if call.has_ellipsis || call.arguments.len() <= position {
            return;
        }
        let Some(format) = self.string(call.arguments[position]) else {
            return;
        };
        let values = &call.arguments[position + 1..];
        let is_spread =
            matches!(values, [value] if matches!(self.tree().node(*value), Node::Call { .. }));
        let Some(count) = count_verbs(format) else {
            return;
        };
        let is_plain = count == 0 && values.is_empty() && !format.contains('%');
        if is_plain && call.is("fmt", "Sprintf") {
            let message = "Nothing is put into this text. Use the text itself.";
            self.report(Rule::EmptyFormat, id, message);
        }
        if count != values.len() && !is_spread {
            let message = format!(
                "The format takes {count} values, but gets {}. Add or remove the ones that don't match.",
                values.len()
            );
            self.report(Rule::FormatArguments, id, message);
        }
    }
}
