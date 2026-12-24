use crate::{
    Rule,
    code::{Code, word},
    fix::Edit,
    token::Token,
};

use super::{Analysis, blocks::BlockKind, outline::Outline};

const DANGLING: &str = "Keep a reference to this task and await it. The event loop can garbage-collect it before it finishes.";
const SLEEP: &str =
    "`time.sleep` blocks the whole event loop. Use `await asyncio.sleep(...)` instead.";
const RAISES: &str = "This passes on any error, even a typo. Name the exception you expect.";
const USELESS_COMPARISON: &str =
    "The result of this comparison is thrown away. Assign it, assert it, or delete it.";
const USELESS_EXPRESSION: &str = "This line does nothing. Call it, assign it, or delete it.";
const NAN: &str = "NaN never equals anything, itself included. Use `math.isnan(...)`.";

impl Analysis<'_> {
    pub(super) fn check_operator(&mut self, index: usize, from: usize, to: usize, code: Code) {
        if code.is_any(b"?`") {
            self.is_unsure = true;
            return;
        }
        let is_comparison = code.is_any(b"<>")
            || matches!(
                code,
                Code::EQUAL | Code::NOT_EQUAL | Code::AT_LEAST | Code::AT_MOST
            );
        if is_comparison {
            self.check_same_path(index, from, to, code);
        } else if code.is(b'%') && index > from && self.code(index - 1) == Code::STRING {
            self.check_percent(index, from);
        }
        if !matches!(code, Code::EQUAL | Code::NOT_EQUAL) {
            return;
        }
        let is_equal = code == Code::EQUAL;
        let next = self.code(index + 1);
        let is_last_operand = index + 2 >= to || !self.code(index + 2).is_any(b".([&|^+-*/%<>");
        let previous = if index > from {
            self.code(index - 1)
        } else {
            Code::NONE
        };
        let is_singleton = |code: Code| matches!(code, word::NONE | word::TRUE | word::FALSE);
        let singleton = if is_singleton(next) && is_last_operand {
            next
        } else if is_singleton(previous) && self.is_first_operand(index - 1, from) {
            previous
        } else {
            if self.is_nan(index + 1) {
                self.report(Rule::NanComparison, index, NAN);
            }
            return;
        };
        let operator = if is_equal { "==" } else { "!=" };
        if singleton != word::NONE && (next == Code::NUMBER || previous == Code::NUMBER) {
            return;
        }
        if singleton == word::NONE {
            let identity = if is_equal { "is" } else { "is not" };
            let message = format!(
                "Use `{identity} None`. `{operator} None` calls the object's own `__eq__`."
            );
            self.report(Rule::SingletonComparison, index, message);
        } else {
            let literal = if singleton == word::TRUE {
                "True"
            } else {
                "False"
            };
            let test = if is_equal == (singleton == word::TRUE) {
                "Test the value itself"
            } else {
                "Test `not` the value"
            };
            self.report(
                Rule::SingletonComparison,
                index,
                format!("{test} instead of `{operator} {literal}`."),
            );
        }
    }

    fn is_first_operand(&self, index: usize, from: usize) -> bool {
        index == from || {
            let before = self.code(index - 1);
            !before.is_any(b"&|^+-*/%<>~") && !matches!(before, word::IS | word::NOT)
        }
    }

    fn is_nan(&self, index: usize) -> bool {
        let is_module = matches!(self.code(index), word::NP | word::NUMPY | word::MATH);
        let is_member = matches!(
            self.code(index + 2),
            word::NAN | word::NAN_UPPER | word::NAN_TITLE
        );
        is_module && self.code(index + 1).is(b'.') && is_member
    }

    pub(super) fn check_identity(&mut self, index: usize, from: usize) {
        let right = if self.code(index + 1) == word::NOT {
            index + 2
        } else {
            index + 1
        };
        let is_literal = |code: Code| code == Code::NUMBER || code.is_string();
        let after = if self.code(right).is_any(b"[{") {
            self.brackets.close_of(right) + 1
        } else {
            right + 1
        };
        let is_right_literal = (after > right + 1 || is_literal(self.code(right)))
            && !self.code(after).is_any(b".[(+*%/")
            && !self.code(after).is_string();
        let is_left_literal = index > from
            && is_literal(self.code(index - 1))
            && (index - 1 == from || !self.code(index - 2).is_any(b".+-*/%"));
        if is_right_literal || is_left_literal {
            let operator = if right == index + 2 { "!=" } else { "==" };
            self.report(
                Rule::LiteralIdentity,
                index,
                format!(
                    "Compare with `{operator}`. `is` checks whether both are the same object, which varies for literals."
                ),
            );
        }
    }

    pub(super) fn check_negation(&mut self, index: usize) {
        if index > 0 && self.code(index - 1) == word::IS {
            return;
        }
        let first = self.code(index + 1);
        let at = if first.is(b'(') {
            let close = self.brackets.close_of(index + 1);
            match self.only_membership(index + 2, close) {
                Some(operator) => operator,
                None => self.operand_end(index + 1),
            }
        } else if first.is_python_name()
            || first == Code::STRING
            || first == Code::NUMBER
            || first.is(b'[')
        {
            self.operand_end(index + 1)
        } else {
            return;
        };
        let better = match self.code(at) {
            word::IN => "not in",
            word::IS if self.code(at + 1) != word::NOT => "is not",
            _ => return,
        };
        let tail = if self.code(index + 1).is(b'(') && at < self.brackets.close_of(index + 1) {
            self.brackets.close_of(index + 1) + 1
        } else {
            at + 1
        };
        let not = self.tokens[index].start()..self.tokens[index + 1].start();
        let edits = if self.is_compared(tail) || self.layout.has_comment(not.clone()) {
            Vec::new()
        } else {
            let operator = self.tokens[at];
            vec![
                Edit::delete(not.start, not.end),
                Edit::replace(operator.start(), operator.end(), better),
            ]
        };
        self.report_with(
            Rule::NegatedOperator,
            index,
            format!("Write `a {better} b`. `not a ...` reads as if `not` applied to `a`."),
            edits,
        );
    }

    /// Whether an expression goes on with a comparison, which would chain with one before it.
    fn is_compared(&self, from: usize) -> bool {
        let mut at = from;
        loop {
            let code = self.code(at);
            let is_comparison = code.is_any(b"<>")
                || matches!(
                    code,
                    word::IN
                        | word::IS
                        | word::NOT
                        | Code::EQUAL
                        | Code::NOT_EQUAL
                        | Code::AT_LEAST
                        | Code::AT_MOST
                );
            if is_comparison {
                return true;
            }
            let ends = code == Code::NONE
                || code.closes()
                || code.is_any(b",;:=")
                || matches!(
                    code,
                    word::AND
                        | word::OR
                        | word::IF
                        | word::ELSE
                        | word::FOR
                        | word::ASYNC
                        | word::AS
                );
            let starts_statement = self.tokens.get(at).is_some_and(Token::starts_line)
                && self.code(at - 1).ends_python_operand();
            if ends || (starts_statement && !code.is_any(b"+-*/%&|^@.([")) {
                return false;
            }
            at = if code.opens() {
                self.brackets.close_of(at) + 1
            } else {
                at + 1
            };
        }
    }

    fn operand_end(&self, from: usize) -> usize {
        let mut at = if self.code(from).opens() {
            self.brackets.close_of(from) + 1
        } else {
            from + 1
        };
        loop {
            let code = self.code(at);
            if code.is(b'.') {
                at += 2;
            } else if code.is_any(b"([") {
                at = self.brackets.close_of(at) + 1;
            } else {
                return at;
            }
        }
    }

    fn only_membership(&self, from: usize, close: usize) -> Option<usize> {
        if self.code(close + 1).is_any(b".([&|^+-*/%<>")
            || self.brackets.holds_comprehension(from - 1)
        {
            return None;
        }
        let mut operator = None;
        let mut at = from;
        while at < close {
            let code = self.code(at);
            let is_operator = matches!(code, word::IN | word::IS);
            let is_combined = matches!(
                code,
                word::AND
                    | word::OR
                    | word::NOT
                    | word::IF
                    | word::LAMBDA
                    | Code::EQUAL
                    | Code::NOT_EQUAL
                    | Code::AT_LEAST
                    | Code::AT_MOST
                    | Code::WALRUS
            );
            if is_combined || code.is_any(b"<>,") || (is_operator && operator.is_some()) {
                return None;
            }
            if is_operator {
                operator = Some(at);
            }
            at = if code.opens() {
                self.brackets.close_of(at) + 1
            } else {
                at + 1
            };
        }
        operator
    }

    pub(super) fn check_call(&mut self, index: usize, from: usize, code: Code, is_deferred: bool) {
        let next = self.code(index + 1);
        if next.is(b'(') {
            match code {
                word::OPEN => self.check_open(index, from),
                word::ZIP => self.check_zip(index),
                word::RUN | word::CALL if self.imported_processes.contains(&code) => {
                    self.check_process(index, index, from);
                }
                word::PRINT => self.note_splices(index + 2),
                _ => {}
            }
        } else if next.is(b'.') && self.block().is_async && !is_deferred {
            self.check_blocking_request(index);
        }
        if code == word::SUBPROCESS
            && next.is(b'.')
            && matches!(self.code(index + 2), word::RUN | word::CALL)
            && self.code(index + 3).is(b'(')
        {
            self.check_process(index, index + 2, from);
        }
        if code == word::REQUESTS && next.is(b'.') && !self.is_test_code {
            self.check_timeout(index);
        }
        if code == word::TIME
            && next.is(b'.')
            && self.code(index + 2) == word::SLEEP
            && self.code(index + 3).is(b'(')
            && self.block().is_async
            && !is_deferred
        {
            self.report(Rule::BlockingSleep, index, SLEEP);
        }
    }

    pub(super) fn check_member(&mut self, index: usize, from: usize, code: Code) {
        if !self.code(index + 1).is(b'(') {
            return;
        }
        self.note_call_in_handler(index);
        let argument = self.code(index + 2);
        let after = self.code(index + 3);
        let is_inspected = self.code(index + 4) == word::AS;
        let catches_all = matches!(argument, word::EXCEPTION | word::BASE_EXCEPTION)
            && !is_inspected
            && (after.is(b')') || (code == word::ASSERT_RAISES && after.is(b',')));
        match code {
            word::STRIP | word::LSTRIP | word::RSTRIP => self.check_strip(index, code),
            word::EXTRACT | word::EXTRACTALL => self.check_unpacking(index),
            word::FORMAT => self.check_format_call(index, from),
            word::LOG_DEBUG
            | word::LOG_INFO
            | word::LOG_WARNING
            | word::LOG_ERROR
            | word::LOG_CRITICAL
            | word::LOG_EXCEPTION => self.check_log_call(index, from),
            word::ASSERT_RAISES | word::RAISES if catches_all => {
                self.report(Rule::BroadRaises, index, RAISES);
            }
            word::UTCNOW | word::UTCFROMTIMESTAMP if self.code(index - 2) == word::DATETIME => {
                let replacement = if code == word::UTCNOW {
                    "datetime.now(timezone.utc)"
                } else {
                    "datetime.fromtimestamp(value, timezone.utc)"
                };
                self.report(
                    Rule::NaiveUtc,
                    index,
                    format!("This returns a time with no timezone. Use `{replacement}`."),
                );
            }
            _ => {}
        }
    }

    pub(super) fn check_tuple_condition(&mut self, at: usize, end: usize) {
        let open = at + 1;
        if !self.code(open).is(b'(') || self.brackets.close_of(open) + 1 != end {
            return;
        }
        let close = self.brackets.close_of(open);
        let mut index = open + 1;
        while index < close {
            let code = self.code(index);
            if matches!(code, word::LAMBDA | word::YIELD) || self.brackets.holds_comprehension(open)
            {
                return;
            }
            if code.is(b',') {
                self.report(
                    Rule::TupleCondition,
                    open,
                    "This is a tuple, so it is always true. Remove the parentheses or the comma.",
                );
                return;
            }
            index = if code.opens() {
                self.brackets.close_of(index) + 1
            } else {
                index + 1
            };
        }
    }

    pub(super) fn check_self_assignment(&mut self, at: usize, end: usize) {
        let is_name = self.code(at).is_python_name() && !self.names.is_in_class_body();
        if is_name && end == at + 3 && self.code(at + 2) == self.code(at) {
            let name = self.text(at);
            let message = format!("`{name}` is assigned to itself. Delete this line.");
            self.report(Rule::SelfAssignment, at, message);
        }
    }

    pub(super) fn check_useless(&mut self, at: usize, outline: &Outline) {
        let first = self.code(at);
        let is_probe = matches!(self.block().kind, BlockKind::Try | BlockKind::With);
        if first == word::ASYNCIO && self.starts_dangling_task(at, outline.end) {
            self.report(Rule::DanglingTask, at, DANGLING);
        }
        if is_probe || outline.is_combined || outline.comma.is_some() {
            return;
        }
        if let Some(comparison) = outline.comparison {
            if !matches!(first, word::NOT | word::LAMBDA) && !first.is(b'*') {
                self.report(Rule::UselessExpression, comparison, USELESS_COMPARISON);
            }
            return;
        }
        if !first.is_python_name() {
            return;
        }
        self.check_forgotten_raise(at, outline.end);
        let mut index = at + 1;
        while index < outline.end {
            if !self.code(index).is(b'.') {
                return;
            }
            index += 2;
        }
        self.report(Rule::UselessExpression, at, USELESS_EXPRESSION);
    }

    fn starts_dangling_task(&self, at: usize, end: usize) -> bool {
        self.code(at + 1).is(b'.')
            && matches!(self.code(at + 2), word::CREATE_TASK | word::ENSURE_FUTURE)
            && self.code(at + 3).is(b'(')
            && self.brackets.close_of(at + 3) + 1 == end
    }
}
