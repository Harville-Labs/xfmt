use crate::{
    code::{Code, word},
    token::Token,
};

const COMPREHENSION: u32 = 1 << 31;

#[derive(Debug, Clone, Copy)]
pub(super) struct Outline {
    pub(super) end: usize,
    pub(super) next: usize,
    pub(super) is_header: bool,
    pub(super) assignment: Option<usize>,
    pub(super) update: Option<usize>,
    pub(super) colon: Option<usize>,
    pub(super) alias: Option<usize>,
    pub(super) comma: Option<usize>,
    pub(super) comparison: Option<usize>,
    pub(super) is_combined: bool,
    pub(super) is_balanced: bool,
}

#[derive(Debug, Default)]
pub(super) struct Brackets {
    closes: Vec<u32>,
    open: Vec<(usize, u32)>,
}

impl Brackets {
    pub(super) fn clear(&mut self, tokens: usize) {
        if self.closes.len() < tokens {
            self.closes.resize(tokens, 0);
        }
    }

    pub(super) fn close_of(&self, open: usize) -> usize {
        (self.closes[open] & !COMPREHENSION) as usize
    }

    pub(super) fn holds_comprehension(&self, open: usize) -> bool {
        self.closes[open] & COMPREHENSION != 0
    }

    pub(super) fn outline(&mut self, tokens: &[Token], from: usize) -> Outline {
        let first = tokens[from].code();
        let stops_at_colon = opens_suite(first);
        self.open.clear();
        let mut outline = Outline {
            end: tokens.len(),
            next: tokens.len(),
            is_header: false,
            assignment: None,
            update: None,
            colon: None,
            alias: None,
            comma: None,
            comparison: None,
            is_combined: false,
            is_balanced: true,
        };
        let mut lambdas = 0usize;
        for (index, token) in tokens.iter().enumerate().skip(from) {
            let code = token.code();
            if let Some(&(open, flags)) = self.open.last() {
                if code.opens() {
                    self.open.push((index, 0));
                } else if code.closes() {
                    self.open.pop();
                    self.closes[open] = u32::try_from(index).unwrap_or_default() | flags;
                } else if code == word::FOR
                    && let Some(innermost) = self.open.last_mut()
                {
                    innermost.1 = COMPREHENSION;
                }
                continue;
            }
            if token.starts_line() && index > from {
                (outline.end, outline.next) = (index, index);
                break;
            }
            match code {
                Code::UPDATE => outline.update = Some(index),
                word::AS => outline.alias = Some(index),
                word::LAMBDA => lambdas += 1,
                word::AND | word::OR | word::IF | word::AWAIT | word::YIELD => {
                    outline.is_combined = true;
                }
                Code::EQUAL
                | Code::NOT_EQUAL
                | Code::AT_MOST
                | Code::AT_LEAST
                | word::IN
                | word::IS => {
                    outline.comparison = Some(index);
                }
                _ if code.opens() => self.open.push((index, 0)),
                _ if code.closes() => outline.is_balanced = false,
                _ if code.is(b'=') && lambdas == 0 => outline.assignment = Some(index),
                _ if code.is(b',') && lambdas == 0 => outline.comma = Some(index),
                _ if code.is_any(b"<>") => {
                    let is_shift =
                        |other: usize| tokens.get(other).is_some_and(|next| next.code() == code);
                    if !is_shift(index + 1) && !is_shift(index.wrapping_sub(1)) {
                        outline.comparison = Some(index);
                    }
                }
                _ if code.is(b';') => {
                    (outline.end, outline.next) = (index, index + 1);
                    break;
                }
                _ if code.is(b':') => {
                    if lambdas > 0 {
                        lambdas -= 1;
                    } else if stops_at_colon {
                        (outline.end, outline.next) = (index, index + 1);
                        outline.is_header = true;
                        break;
                    } else if outline.colon.is_none() {
                        outline.colon = Some(index);
                    }
                }
                _ => {}
            }
        }
        outline.is_balanced &= self.open.is_empty() && (outline.is_header || !stops_at_colon);
        outline
    }
}

fn opens_suite(code: Code) -> bool {
    matches!(
        code,
        word::IF
            | word::ELIF
            | word::ELSE
            | word::FOR
            | word::WHILE
            | word::WITH
            | word::TRY
            | word::EXCEPT
            | word::FINALLY
            | word::DEF
            | word::CLASS
            | word::ASYNC
    )
}
