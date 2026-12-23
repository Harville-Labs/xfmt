//! Measures blocks and functions in the languages that write them with braces.

mod native;
mod parts;
mod script;

use std::path::Path;

use xfmt_syntax::Syntax;

use crate::{
    Finding, Limits, Rule,
    code::{Code, word},
    curly::holds_tests,
    nesting::Nesting,
    token::Token,
};

use self::parts::{Bracket, Function, Header, Phase};

const LONGEST_ATTRIBUTE: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    /// Functions aren't measured.
    Unread,
    /// A word such as `fn` starts a function.
    Keyword(Code),
    Script,
    Native {
        has_directives: bool,
    },
}

struct Reader<'a> {
    style: Style,
    limits: Limits,
    source: &'a [u8],
    tokens: &'a [Token],
    findings: &'a mut Vec<Finding>,
    brackets: Vec<Bracket>,
    functions: Vec<Function>,
    conditions: Vec<usize>,
    header: Option<Header>,
    lines: usize,
    /// Whether an `impl` that has started is for a trait.
    implementation: Option<bool>,
    /// Whether an attribute marks the item that follows as a test.
    marks_test: bool,
    nesting: Nesting,
}

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &[Token],
    limits: Limits,
    findings: &mut Vec<Finding>,
) {
    let style = match syntax.name {
        "Rust" | "Zig" => Style::Keyword(word::FN),
        "Swift" => Style::Keyword(word::FUNC),
        "Kotlin" => Style::Keyword(word::FUN),
        "TypeScript" => Style::Script,
        "C" | "C++" => Style::Native {
            has_directives: true,
        },
        "Java" | "C#" => Style::Native {
            has_directives: false,
        },
        "Go" => Style::Unread,
        _ => return,
    };
    let mut reader = Reader {
        style,
        limits,
        source,
        tokens,
        findings,
        brackets: Vec::new(),
        functions: Vec::new(),
        conditions: Vec::new(),
        header: None,
        lines: 0,
        implementation: None,
        marks_test: false,
        nesting: Nesting::default(),
    };
    if style == Style::Unread {
        reader.read_nesting();
    } else {
        reader.read(holds_tests(path));
    }
}

impl Reader<'_> {
    fn read_nesting(&mut self) {
        for (index, token) in self.tokens.iter().enumerate() {
            let code = token.code();
            if code.is_listed() {
                self.nesting.word(self.tokens, index, code, false);
            } else if code < Code::STRING {
                self.nesting
                    .symbol(code, self.limits.nesting, self.findings);
            }
        }
    }

    fn read(&mut self, skips_functions: bool) {
        let has_directives = self.style
            == Style::Native {
                has_directives: true,
            };
        let is_native = matches!(self.style, Style::Native { .. });
        let is_script = self.style == Style::Script;
        let mut in_directive = false;
        let mut skips_functions = skips_functions;
        let tokens = self.tokens;
        for (index, token) in tokens.iter().enumerate() {
            let code = token.code();
            if token.starts_line() {
                self.lines += usize::from(self.is_statement(code));
                in_directive = has_directives && code.is(b'#');
                if in_directive && !skips_functions {
                    skips_functions = !self.directive(index + 1);
                }
            }
            let is_listed = code.is_listed();
            if is_listed {
                self.nesting.word(tokens, index, code, is_script);
            } else if code < Code::STRING {
                self.nesting
                    .symbol(code, self.limits.nesting, self.findings);
            } else if code != Code::ARROW && (!is_native || self.header.is_none()) {
                continue;
            }
            if skips_functions || in_directive {
                continue;
            }
            if code.is_word() {
                if !is_script {
                    self.word(index, code);
                }
                continue;
            }
            match u8::try_from(code.0).unwrap_or_default() {
                b'(' | b'[' | b'{' => self.open(index, code),
                b')' | b']' | b'}' => skips_functions = !self.close(index, code),
                b',' | b'<' | b'>' | b';' => self.symbol(index, code),
                _ if self.header.is_some() => self.symbol(index, code),
                _ => {}
            }
        }
    }

    /// Whether a line that begins with this token is not the rest of the line above.
    fn is_statement(&self, code: Code) -> bool {
        !(code.closes() || code.is_any(b".|&?:=,"))
            && self
                .brackets
                .last()
                .is_none_or(|bracket| bracket.holds_statements)
    }

    /// Whether a brace opens a block, and not a value such as an object.
    fn holds_statements(&self, brace: usize) -> bool {
        let before = self.previous(brace);
        let is_inside_value = self
            .brackets
            .last()
            .is_some_and(|bracket| !bracket.holds_statements);
        if before == Code::ARROW {
            return true;
        }
        let opens_value = match self.style {
            Style::Script => {
                before.is_any(b"([,=?&|<")
                    || before == word::RETURN
                    || before == word::CONST
                    || before == word::LET
            }
            Style::Native { .. } => before.is_any(b"([,="),
            Style::Keyword(_) | Style::Unread => before.is_any(b"([,"),
        };
        !opens_value && !(is_inside_value && before.is(b':'))
    }

    fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    fn previous(&self, index: usize) -> Code {
        index.checked_sub(1).map_or(Code::NONE, |at| self.code(at))
    }

    fn text(&self, index: usize) -> &[u8] {
        self.tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(self.source))
    }

    /// Reads `#if` and its branches as if only the last branch were there.
    fn directive(&mut self, name: usize) -> bool {
        match self.text(name) {
            b"if" | b"ifdef" | b"ifndef" => self.conditions.push(self.brackets.len()),
            b"else" | b"elif" => {
                let depth = self.conditions.last().copied().unwrap_or_default();
                if self.brackets.len() < depth {
                    return false;
                }
                let dropped = self.brackets[depth..].iter();
                let functions = dropped.filter(|bracket| bracket.opens_function).count();
                self.functions
                    .truncate(self.functions.len().saturating_sub(functions));
                self.brackets.truncate(depth);
                self.header = None;
            }
            b"endif" => {
                self.conditions.pop();
            }
            _ => {}
        }
        true
    }

    fn word(&mut self, index: usize, code: Code) {
        match self.style {
            Style::Keyword(keyword) if code == keyword && self.code(index + 1).is_word() => {
                self.header = Some(Header {
                    name: index + 1,
                    depth: self.brackets.len(),
                    is_named: true,
                    is_inherited: self.is_inherited(index),
                    parameters: None,
                    phase: Phase::AfterParameters,
                });
            }
            Style::Keyword(word::FN) if self.header.is_none() => match code {
                word::IMPL => self.implementation = Some(false),
                word::FOR if self.implementation.is_some() => self.implementation = Some(true),
                word::TEST | word::RSTEST | word::BENCH if self.is_marking_test(index) => {
                    self.marks_test = true;
                }
                _ => {}
            },
            Style::Native { .. } if self.header.is_some() => self.native_word(index),
            _ => {}
        }
    }

    fn is_test(&self) -> bool {
        self.brackets.last().is_some_and(|bracket| bracket.is_test)
    }

    /// Whether the word is in `#[test]`, `#[tokio::test]` or `#[cfg(test)]`.
    fn is_marking_test(&self, index: usize) -> bool {
        let Some(open) = self
            .brackets
            .iter()
            .rev()
            .take(3)
            .find(|bracket| bracket.is_attribute)
        else {
            return false;
        };
        let first = open.at + 1;
        if index > first + LONGEST_ATTRIBUTE {
            return false;
        }
        let is_path = (first..index).all(|at| self.code(at).is_word() || self.code(at).is(b':'));
        let is_negated = (first..index).any(|at| self.code(at) == word::NOT);
        is_path || (self.code(first) == word::CFG && !is_negated)
    }

    fn is_inherited(&self, keyword: usize) -> bool {
        let in_implementation = self
            .brackets
            .last()
            .is_some_and(|bracket| bracket.is_implementation);
        let is_marked = (keyword.saturating_sub(4)..keyword)
            .any(|at| matches!(self.text(at), b"extern" | b"override"));
        in_implementation || is_marked
    }

    fn symbol(&mut self, index: usize, code: Code) {
        if let Some(bracket) = self.brackets.last_mut() {
            if code.is(b'<') {
                bracket.angles += 1;
            } else if code.is(b'>') {
                bracket.angles = bracket.angles.saturating_sub(1);
            } else if code.is(b',') && bracket.angles == 0 {
                bracket.commas += 1;
            }
        }
        let Some(header) = self.header else {
            if code.is(b';') {
                self.implementation = None;
                self.marks_test = false;
            }
            return;
        };
        if header.depth != self.brackets.len() {
            return;
        }
        let ends_header = match self.style {
            Style::Keyword(_) => code.is_any(b";="),
            Style::Script => code.is_any(b";=,"),
            Style::Native { .. } => !self.continues_native_header(index, code),
            Style::Unread => true,
        };
        if ends_header {
            self.header = None;
        }
    }

    fn open(&mut self, index: usize, code: Code) {
        let mut bracket = Bracket {
            code,
            at: index,
            commas: 0,
            angles: 0,
            holds_parameters: false,
            opens_function: false,
            is_implementation: false,
            is_attribute: false,
            is_test: self.is_test(),
            holds_statements: false,
        };
        if code.is(b'(') {
            if let (Style::Keyword(_), Some(header)) = (self.style, self.header) {
                bracket.holds_parameters = header.parameters.is_none()
                    && header.depth == self.brackets.len()
                    && (index == header.name + 1 || self.previous(index).is(b'>'));
            }
        } else if code.is(b'[') {
            bracket.is_attribute = self.previous(index).is(b'#');
        } else if code.is(b'{') {
            bracket.is_test |= std::mem::take(&mut self.marks_test);
            if let Some(header) = self.header_of_body(index) {
                bracket.opens_function = true;
                bracket.holds_statements = true;
                self.enter(&header);
            } else {
                bracket.holds_statements = self.holds_statements(index);
                bracket.is_implementation = self.implementation.take() == Some(true);
            }
        }
        self.brackets.push(bracket);
    }

    /// The function that a brace opens, if it does.
    fn header_of_body(&mut self, index: usize) -> Option<Header> {
        if self.style == Style::Script && self.previous(index) == Code::ARROW {
            return self.arrow(index);
        }
        let depth = self.brackets.len();
        let header = self
            .header
            .filter(|header| header.depth == depth && header.parameters.is_some())?;
        let is_body = match self.style {
            Style::Keyword(_) | Style::Unread => true,
            Style::Script => !self.previous(index).is_any(b":<|&,[("),
            Style::Native { .. } => {
                header.phase != Phase::Initializers || self.previous(index).is_any(b")}")
            }
        };
        if !is_body {
            return None;
        }
        self.header = None;
        let is_checked = header.is_named || self.functions.is_empty();
        is_checked.then_some(header)
    }

    fn enter(&mut self, header: &Header) {
        self.functions.push(Function {
            name: header.name,
            first_line: self.lines,
            inner_lines: 0,
            is_reported: header.is_named,
        });
        let parameters = header.parameters.unwrap_or_default();
        let is_macro = self
            .text(header.name)
            .iter()
            .all(|byte| byte.is_ascii_uppercase() || *byte == b'_');
        if parameters > self.limits.parameters && !header.is_inherited && !is_macro {
            self.report(
                Rule::ParameterCount,
                header.name,
                too_many(parameters, self.limits.parameters),
            );
        }
    }

    fn close(&mut self, index: usize, code: Code) -> bool {
        let Some(bracket) = self.brackets.pop() else {
            return false;
        };
        let is_pair = (bracket.code.is(b'(') && code.is(b')'))
            || (bracket.code.is(b'[') && code.is(b']'))
            || (bracket.code.is(b'{') && code.is(b'}'));
        if !is_pair {
            return false;
        }
        if bracket.opens_function {
            self.leave(bracket.is_test);
        }
        if let Some(header) = self.header
            && (header.depth > self.brackets.len()
                || (code.is(b'}') && matches!(self.style, Style::Keyword(_))))
        {
            self.header = None;
        }
        if code.is(b')') {
            self.close_parameters(index, &bracket);
        }
        true
    }

    fn close_parameters(&mut self, index: usize, bracket: &Bracket) {
        match self.style {
            Style::Keyword(_) => {
                let parameters = bracket.holds_parameters.then(|| self.count(index, bracket));
                if let (Some(parameters), Some(header)) = (parameters, self.header.as_mut()) {
                    header.parameters = Some(parameters);
                }
            }
            Style::Unread => {}
            Style::Script => self.script_parameters(index, bracket),
            Style::Native { .. } => self.native_parameters(index, bracket),
        }
    }

    /// How many values the parameters take, without the one a method is called on.
    fn count(&self, close: usize, bracket: &Bracket) -> usize {
        let first = bracket.at + 1;
        let is_empty = first == close || (first + 1 == close && self.text(first) == b"void");
        if is_empty {
            return 0;
        }
        let has_trailing_comma = self.code(close - 1).is(b',');
        let has_receiver = (first..close.min(first + 5))
            .take_while(|&at| !self.code(at).is_any(b",("))
            .any(|at| matches!(self.text(at), b"self" | b"this"));
        (bracket.commas + 1)
            .saturating_sub(usize::from(has_trailing_comma))
            .saturating_sub(usize::from(has_receiver))
    }

    fn leave(&mut self, is_test: bool) {
        let Some(function) = self.functions.pop() else {
            return;
        };
        let all_lines = self.lines - function.first_line;
        let lines = all_lines.saturating_sub(function.inner_lines);
        if let Some(outer) = self.functions.last_mut() {
            outer.inner_lines += if function.is_reported { all_lines } else { 0 };
        }
        if lines > self.limits.function_lines && !is_test {
            self.report(
                Rule::FunctionLength,
                function.name,
                too_long(lines, self.limits.function_lines),
            );
        }
    }

    fn report(&mut self, rule: Rule, index: usize, message: String) {
        let offset = self.tokens[index].start();
        self.findings.push(Finding::new(rule, offset, message));
    }
}

pub(crate) fn too_long(lines: usize, most: usize) -> String {
    format!(
        "{lines} lines of code, over the limit of {most}. Move its steps into functions with names."
    )
}

pub(crate) fn too_many(parameters: usize, most: usize) -> String {
    format!(
        "{parameters} parameters, over the limit of {most}. Group the ones that belong together in a type."
    )
}
