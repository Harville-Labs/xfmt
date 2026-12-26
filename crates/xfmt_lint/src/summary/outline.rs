use std::ops::Range;

use crate::{
    code::{Code, word},
    token::Token,
};

use super::{Script, code_at, lua};

/// A function inside more functions than this is only part of the ones around it.
const DEEPEST_FUNCTION: usize = 4;
const LONGEST_TYPE: usize = 64;

/// The tokens of a function's body, without its braces.
#[derive(Debug, Clone)]
pub(super) struct Body {
    /// The token of its name, or where it starts if it has none.
    pub(super) name: usize,
    pub(super) is_named: bool,
    /// The tokens between the parentheses after its name.
    pub(super) parameters: Range<usize>,
    pub(super) start: usize,
    pub(super) end: usize,
}

/// Finds the functions of a file.
#[derive(Default)]
pub(super) struct Outline {
    pub(super) bodies: Vec<Body>,
    open: Vec<Open>,
    /// The bodies that haven't ended yet, by their index and what closes them.
    unfinished: Vec<(usize, usize)>,
}

/// A bracket that is still open, or the file.
#[derive(Debug, Clone, Copy)]
struct Open {
    code: Code,
    at: usize,
    /// The last parentheses that closed in the current statement.
    parentheses: Option<(usize, usize)>,
    /// The name after `fn` in the current statement.
    header: Option<usize>,
    is_body: bool,
}

impl Open {
    fn new(code: Code, at: usize) -> Self {
        Self {
            code,
            at,
            parentheses: None,
            header: None,
            is_body: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Keyword(Code),
    Script,
    Native,
}

impl Outline {
    pub(super) fn read(&mut self, script: &Script, tokens: &[Token]) {
        self.bodies.clear();
        self.unfinished.clear();
        let style = match script.syntax.name {
            "Python" => {
                self.read_python(script.source, tokens);
                return;
            }
            "Luau" | "Lua" => {
                lua::read(script.source, tokens, DEEPEST_FUNCTION, &mut self.bodies);
                self.bodies.retain(|body| body.end > body.start);
                return;
            }
            "Rust" | "Zig" => Style::Keyword(word::FN),
            "Go" | "Swift" => Style::Keyword(word::FUNC),
            "Kotlin" => Style::Keyword(word::FUN),
            "TypeScript" => Style::Script,
            "C" | "C++" | "Java" | "C#" | "Shell" | "Zsh" => Style::Native,
            _ => return,
        };
        self.read_braces(script, tokens, style);
        self.bodies.retain(|body| body.end > body.start);
    }

    fn read_braces(&mut self, script: &Script, tokens: &[Token], style: Style) {
        let has_directives = matches!(script.syntax.name, "C" | "C++");
        self.open.clear();
        self.open.push(Open::new(Code::NONE, 0));
        let mut in_directive = false;
        for (index, token) in tokens.iter().enumerate() {
            let code = token.code();
            if has_directives && token.starts_line() {
                in_directive = code.is(b'#');
            }
            if in_directive {
                continue;
            }
            if code.is_word() {
                if style == Style::Keyword(code)
                    && let Some(open) = self.open.last_mut()
                {
                    open.header = name_after(tokens, index);
                }
                continue;
            }
            if code.is_any(b"([{") {
                self.open_bracket(tokens, index, style);
            } else if code.is_any(b")]}") {
                let is_end_of_pattern = code.is(b')')
                    && self.open.last().is_some_and(|open| open.code.is(b'{'))
                    && matches!(script.syntax.name, "Shell" | "Zsh");
                if is_end_of_pattern {
                    continue;
                }
                if self.open.len() < 2 {
                    return;
                }
                let Some(closed) = self.open.pop() else {
                    return;
                };
                if closed.is_body
                    && let Some((body, _)) = self.unfinished.pop()
                {
                    self.bodies[body].end = index;
                }
                if closed.code.is(b'(')
                    && code.is(b')')
                    && let Some(outer) = self.open.last_mut()
                {
                    let is_header = outer.parentheses.is_some_and(|(_, close)| {
                        style == Style::Native && code_at(tokens, close + 1).is(b':')
                    });
                    if !is_header {
                        outer.parentheses = Some((closed.at, index));
                    }
                }
            } else if code.is(b';')
                && let Some(open) = self.open.last_mut()
            {
                open.parentheses = None;
                open.header = None;
            }
        }
    }

    fn open_bracket(&mut self, tokens: &[Token], index: usize, style: Style) {
        let mut open = Open::new(tokens[index].code(), index);
        if open.code.is(b'{')
            && let Some(outer) = self.open.last_mut()
        {
            let name = name_of(tokens, index, outer, style);
            let parameters = outer.parentheses;
            if !before_is_type(tokens, index, style) {
                outer.header = None;
                outer.parentheses = None;
            }
            if let Some((name, is_named)) = name
                && self.unfinished.len() < DEEPEST_FUNCTION
            {
                open.is_body = true;
                self.unfinished.push((self.bodies.len(), 0));
                self.bodies.push(Body {
                    name,
                    is_named,
                    parameters: parameters.map_or(0..0, |(open, close)| open + 1..close),
                    start: index + 1,
                    end: 0,
                });
            }
        }
        self.open.push(open);
    }

    fn read_python(&mut self, source: &[u8], tokens: &[Token]) {
        let mut depth = 0usize;
        for (index, token) in tokens.iter().enumerate() {
            let code = token.code();
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.saturating_sub(1);
            }
            if !token.starts_line() || depth > usize::from(code.opens()) || code.closes() {
                continue;
            }
            let is_function = code == word::DEF
                || (code == word::ASYNC && code_at(tokens, index + 1) == word::DEF);
            if self.unfinished.is_empty() && !is_function {
                continue;
            }
            let indent = token.indent(source);
            while let Some(&(body, header_indent)) = self.unfinished.last()
                && indent <= header_indent
            {
                self.bodies[body].end = index;
                self.unfinished.pop();
            }
            if is_function && self.unfinished.len() < DEEPEST_FUNCTION {
                let name = index + 1 + usize::from(code == word::ASYNC);
                if let Some((parameters, start)) = python_body(tokens, name) {
                    self.unfinished.push((self.bodies.len(), indent));
                    self.bodies.push(Body {
                        name,
                        is_named: true,
                        parameters,
                        start,
                        end: 0,
                    });
                }
            }
        }
        for (body, _) in self.unfinished.drain(..) {
            self.bodies[body].end = tokens.len();
        }
    }
}

/// The parameters of a Python function, and its first statement that isn't its docstring.
fn python_body(tokens: &[Token], name: usize) -> Option<(Range<usize>, usize)> {
    let mut depth = 0usize;
    let mut parameters = name + 2..name + 2;
    for (index, token) in tokens.iter().enumerate().skip(name) {
        let code = token.code();
        if code.opens() {
            depth += 1;
        } else if code.closes() {
            depth = depth.saturating_sub(1);
            if depth == 0 && parameters.is_empty() {
                parameters.end = index;
            }
        } else if depth == 0 && code.is(b':') {
            let mut start = index + 1;
            while tokens
                .get(start)
                .is_some_and(|first| first.starts_line() && first.code().is_string())
                && tokens.get(start + 1).is_some_and(Token::starts_line)
            {
                start += 1;
            }
            return Some((parameters, start));
        }
    }
    None
}

/// The name after `func`, which in Go can follow the receiver of a method.
fn name_after(tokens: &[Token], keyword: usize) -> Option<usize> {
    let mut at = keyword + 1;
    if code_at(tokens, at).is(b'(') {
        let end = (at..at + LONGEST_TYPE).find(|&index| code_at(tokens, index).is(b')'))?;
        at = end + 1;
    }
    let is_function = code_at(tokens, at).is_word() && code_at(tokens, at + 1).is_any(b"(<[");
    is_function.then_some(at)
}

/// Whether the brace belongs to a type such as `interface{}` in the header of a function.
fn before_is_type(tokens: &[Token], brace: usize, style: Style) -> bool {
    let before = code_at(tokens, brace.saturating_sub(1));
    match style {
        Style::Keyword(word::FUNC) => before == word::INTERFACE || before == word::STRUCT,
        Style::Script => before.is_any(b":<|&,"),
        Style::Keyword(_) | Style::Native => false,
    }
}

/// The name of the function whose body a brace opens, or where it starts if it has none.
fn name_of(tokens: &[Token], brace: usize, open: &Open, style: Style) -> Option<(usize, bool)> {
    let before = code_at(tokens, brace.checked_sub(1)?);
    if before_is_type(tokens, brace, style) || before.is_any(b"=,([") {
        return None;
    }
    match style {
        Style::Keyword(_) => Some((open.header?, true)),
        Style::Script if before == Code::ARROW => {
            let start = match open.parentheses {
                Some((start, end)) if end + 2 == brace || code_at(tokens, end + 1).is(b':') => {
                    start
                }
                _ => brace.checked_sub(2)?,
            };
            Some(name_of_value(tokens, start))
        }
        Style::Script => {
            let (start, end) = open.parentheses?;
            let follows = end + 1 == brace || code_at(tokens, end + 1).is(b':');
            let name = before_generics(tokens, start)?;
            let code = code_at(tokens, name);
            if !follows || is_control(code) {
                None
            } else if code == word::FUNCTION {
                Some(name_of_value(tokens, name))
            } else {
                code.is_word().then_some((name, true))
            }
        }
        Style::Native => {
            let (start, _) = open.parentheses?;
            let name = start.checked_sub(1)?;
            let code = code_at(tokens, name);
            (code.is_word() && !is_control(code)).then_some((name, true))
        }
    }
}

/// The token before `(`, or before the `<T>` in front of it.
fn before_generics(tokens: &[Token], parenthesis: usize) -> Option<usize> {
    let before = parenthesis.checked_sub(1)?;
    if !code_at(tokens, before).is(b'>') {
        return Some(before);
    }
    let from = before.saturating_sub(LONGEST_TYPE);
    let angle = (from..before)
        .rev()
        .find(|&index| code_at(tokens, index).is(b'<'))?;
    angle.checked_sub(1)
}

/// The name that a function gets from what stands before it, as in `name = () => {}`.
fn name_of_value(tokens: &[Token], start: usize) -> (usize, bool) {
    let mut first = start;
    if let Some(before) = before_generics(tokens, first)
        && code_at(tokens, first - 1).is(b'>')
    {
        first = before + 1;
    }
    while first > 0 && code_at(tokens, first - 1) == word::ASYNC {
        first -= 1;
    }
    let is_value = first > 1 && code_at(tokens, first - 1).is_any(b"=:");
    if is_value && code_at(tokens, first - 2).is_word() {
        (first - 2, true)
    } else {
        (start, false)
    }
}

fn is_control(code: Code) -> bool {
    matches!(
        code,
        word::IF
            | word::FOR
            | word::WHILE
            | word::SWITCH
            | word::CATCH
            | word::WITH
            | word::AWAIT
            | word::RETURN
            | word::USING
            | word::LOCK
    )
}
