use crate::{
    Rule,
    functions::{too_long, too_many},
};

use super::{Analysis, blocks::Size};

impl Analysis<'_> {
    /// Checks a function that ends before the current line.
    pub(super) fn check_length(&mut self, size: Size) {
        let all_lines = self.lines - size.lines_before;
        let mut outer = self.blocks.iter_mut().rev();
        if let Some(outer) = outer.find_map(|block| block.size.as_mut()) {
            outer.inner_lines += all_lines;
        }
        let lines = all_lines.saturating_sub(size.inner_lines);
        let most = self.limits.function_lines;
        if lines > most && !self.is_test_code {
            self.report(Rule::FunctionLength, size.name, too_long(lines, most));
        }
    }

    /// Counts the parameters that a call has to pass and may pass without a name.
    pub(super) fn check_parameters(&mut self, name: usize, open: usize, close: usize) {
        let mut count = 0;
        let mut at = open + 1;
        if matches!(self.text(at), "self" | "cls") {
            at = self.end_of_part(at, close, b",") + 1;
        }
        while at < close && !self.code(at).is(b'*') {
            let end = self.end_of_part(at, close, b",=");
            let is_optional = self.code(end).is(b'=');
            if !is_optional && !self.code(at).is(b'/') {
                count += 1;
            }
            at = self.end_of_part(end, close, b",") + 1;
        }
        let most = self.limits.parameters;
        if count > most && !self.is_test_code {
            self.report(Rule::ParameterCount, name, too_many(count, most));
        }
    }
}
