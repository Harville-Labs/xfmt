use crate::{
    Finding, Rule,
    code::{Code, word},
    token::Token,
};

/// Follows the blocks of a language that writes them with braces.
#[derive(Default)]
pub(crate) struct Nesting {
    /// The depth around each open brace that starts a block.
    open: Vec<Option<usize>>,
    depth: usize,
    /// Where the block starts whose brace may follow, and whether it belongs to the one before.
    pending: Option<(usize, bool)>,
    parentheses: usize,
}

impl Nesting {
    #[inline]
    pub(crate) fn word(&mut self, tokens: &[Token], index: usize, code: Code, is_script: bool) {
        let is_continuation = matches!(code, word::ELSE | word::CATCH | word::FINALLY);
        if !(is_continuation || starts_block(code)) || self.pending.is_some() {
            return;
        }
        let is_member = index > 0 && tokens[index - 1].code().is(b'.');
        let next = tokens.get(index + 1);
        let is_key = is_script && next.is_some_and(|next| next.code().is(b':'));
        if !is_member && !is_key {
            self.pending = Some((tokens[index].start(), is_continuation));
        }
    }

    #[inline]
    pub(crate) fn symbol(&mut self, code: Code, most: usize, findings: &mut Vec<Finding>) {
        if code.is(b'(') {
            self.parentheses += 1;
        } else if code.is(b')') {
            self.parentheses = self.parentheses.saturating_sub(1);
        } else if code.is(b'{') {
            let opened = self.pending.take();
            self.open.push(opened.map(|_| self.depth));
            if let Some((start, is_continuation)) = opened {
                self.depth += 1;
                if !is_continuation {
                    report(self.depth, most, start, findings);
                }
            }
        } else if code.is(b'}') {
            if let Some(Some(outer)) = self.open.pop() {
                self.depth = outer;
            }
            self.pending = None;
        } else if code.is(b';') && self.parentheses == 0 {
            self.pending = None;
        }
    }
}

fn starts_block(code: Code) -> bool {
    matches!(
        code,
        word::IF
            | word::FOR
            | word::WHILE
            | word::TRY
            | word::SWITCH
            | word::MATCH
            | word::LOOP
            | word::DO
            | word::SELECT
    )
}

pub(crate) fn report(depth: usize, most: usize, offset: usize, findings: &mut Vec<Finding>) {
    if depth == most + 1 {
        let message = format!(
            "Nested {depth} levels deep, over the limit of {most}. Return early or extract a function."
        );
        findings.push(Finding::new(Rule::Nesting, offset, message));
    }
}
