mod asserts;
mod branches;
mod c;
mod callbacks;
mod cases;
mod caught;
mod causes;
mod children;
mod conditions;
mod directives;
mod flow;
mod imports;
mod locals;
mod loops;
mod mistakes;
mod order;
mod processes;
mod repeats;
mod responses;
mod returns;
mod rust;
mod rust_flow;
mod signatures;
mod silenced;
mod sorting;
mod typescript;
mod unused;
mod usage;

use std::{cell::OnceCell, path::Path};

use xfmt_syntax::{Kind, Syntax};

use crate::{
    Finding, Message, Rule,
    code::{Code, word},
    compiler::Compilers,
    component::Surroundings,
    fix::{Edit, Fix},
    interner::Interner,
    place::Place,
    test_module::TestModules,
    text::Text,
    token::{Token, Tokens},
    variants::Variants,
};

const UNPAIRED: u32 = u32::MAX;

#[derive(Default)]
pub(crate) struct Curly {
    partners: Vec<u32>,
    open: Vec<u32>,
    cases: Vec<flow::Case>,
    usage: usage::Usage,
    imports: Vec<imports::Import>,
    pub(crate) compilers: Compilers,
    pub(crate) test_modules: TestModules,
    pub(crate) variants: Variants,
    pub(crate) requires_types: bool,
}

pub(crate) struct Input<'a> {
    pub(crate) path: &'a Path,
    pub(crate) syntax: &'a Syntax,
    pub(crate) source: &'a [u8],
    pub(crate) layout: Text<'a>,
    /// The rest of the file, when the source is a script inside one.
    pub(crate) surroundings: Option<&'a Surroundings<'a>>,
}

impl<'a> Input<'a> {
    fn doc_comments(&self) -> impl Iterator<Item = &'a [u8]> {
        let source = self.source;
        self.layout
            .spans
            .iter()
            .filter(|span| span.kind == Kind::BlockComment)
            .map(|span| &source[span.start..span.end])
            .filter(|text| text.starts_with(b"/**"))
    }
}

struct Analysis<'a> {
    input: &'a Input<'a>,
    tokens: &'a [Token],
    interner: &'a mut Interner,
    partners: &'a [u32],
    cases: &'a mut Vec<flow::Case>,
    usage: &'a mut usage::Usage,
    /// The imports at the top level.
    imports: &'a mut Vec<imports::Import>,
    compilers: &'a mut Compilers,
    test_modules: &'a mut TestModules,
    variants: &'a mut Variants,
    requires_types: bool,
    findings: &'a mut Vec<Finding>,
    language: Language,
    directives: u64,
    /// The last `return` or `throw` so far.
    last_exit: usize,
    open: &'a mut Vec<u32>,
    state: State,
}

/// What the rules for Rust, C and C++ remember on their way through a file.
#[derive(Default)]
struct State {
    /// The tokens before this one are in a test.
    test_end: usize,
    holds_tests: OnceCell<bool>,
    /// Whether the file imports what starts programs in Node.js, and in Bun.
    starts_programs: OnceCell<(bool, bool)>,
    /// The braces and the keyword of each open loop.
    loops: Vec<(usize, usize)>,
    last_continue: usize,
    guards: Vec<rust_flow::Guard>,
    /// The token after the last line that starts with `#`.
    last_directive: usize,
    definitions: u64,
    /// How many functions take an owned type by reference.
    signatures: usize,
    sections: usize,
    open_sections: Vec<usize>,
    includes: Vec<directives::Include>,
    /// A `#pragma GCC diagnostic push` was there.
    has_pushed: bool,
    /// What `suppression` found out about this file, once something asked.
    holds_foreign_code: Option<bool>,
    is_built_in_variants: Option<bool>,
    keeps_asserts: OnceCell<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    TypeScript,
    Rust,
    C,
    Cpp,
}

pub(crate) fn holds_tests(path: &Path) -> bool {
    let stem = path.file_stem().and_then(|stem| stem.to_str());
    let is_test_folder = |name: &str| name.ends_with("e2e") || name.ends_with("-tests");
    let mut folders = path.iter().filter_map(|part| part.to_str());
    Place::of(path).holds_test_code
        || folders.any(is_test_folder)
        || stem.is_some_and(|stem| {
            stem.starts_with("test") || stem.ends_with("_tests") || stem == "build"
        })
}

impl Curly {
    pub(crate) fn check(
        &mut self,
        input: &Input,
        tokens: &mut Tokens,
        findings: &mut Vec<Finding>,
    ) {
        let language = match input.syntax.name {
            "TypeScript" => Language::TypeScript,
            "Rust" => Language::Rust,
            "C" => Language::C,
            "C++" => Language::Cpp,
            _ => return,
        };
        let is_paired = self.pair(&tokens.list, language);
        self.cases.clear();
        self.imports.clear();
        let mut analysis = Analysis {
            input,
            tokens: &tokens.list,
            interner: &mut tokens.interner,
            partners: &self.partners,
            cases: &mut self.cases,
            usage: &mut self.usage,
            imports: &mut self.imports,
            compilers: &mut self.compilers,
            test_modules: &mut self.test_modules,
            variants: &mut self.variants,
            requires_types: self.requires_types,
            findings,
            language,
            directives: 0,
            last_exit: 0,
            open: &mut self.open,
            state: State::default(),
        };
        if is_paired {
            analysis.open.clear();
            analysis.run();
        }
        analysis.check_file();
    }

    fn pair(&mut self, tokens: &[Token], language: Language) -> bool {
        self.partners.clear();
        self.partners.resize(tokens.len(), UNPAIRED);
        self.open.clear();
        let has_directives = matches!(language, Language::C | Language::Cpp);
        let mut in_directive = false;
        for (index, token) in tokens.iter().enumerate() {
            let code = token.code();
            if has_directives && token.starts_line() {
                in_directive = code.is(b'#');
            }
            if in_directive || code.is_word() {
                continue;
            }
            let position = u32::try_from(index).unwrap_or(UNPAIRED);
            if code.is_any(b"([{") {
                self.open.push(position);
                continue;
            }
            let opener = match code {
                _ if code.is(b')') => b'(',
                _ if code.is(b']') => b'[',
                _ if code.is(b'}') => b'{',
                _ => continue,
            };
            let Some(open) = self.open.pop() else {
                return false;
            };
            if !tokens[open as usize].code().is(opener) {
                return false;
            }
            self.partners[open as usize] = position;
            self.partners[index] = open;
        }
        self.open.is_empty()
    }
}

impl Analysis<'_> {
    fn run(&mut self) {
        let has_directives = matches!(self.language, Language::C | Language::Cpp);
        let mut in_directive = false;
        for index in 0..self.tokens.len() {
            let token = self.tokens[index];
            let code = token.code();
            if has_directives && token.starts_line() {
                in_directive = code.is(b'#');
                self.directives += u64::from(in_directive);
            }
            if in_directive {
                self.state.last_directive = index + 1;
                if code.is(b'#') && token.starts_line() {
                    self.check_directive(index);
                }
                continue;
            }
            let is_idle = match self.language {
                Language::Rust => !self.can_start_finding(index, code),
                Language::TypeScript => {
                    code.is_any(b".,;:<>") || (code.is_word() && !code.is_listed())
                }
                Language::C | Language::Cpp => false,
            };
            if is_idle {
                continue;
            }
            if code.is_any(b")]}") {
                self.open.pop();
            }
            self.check_flow(index, code);
            match self.language {
                Language::TypeScript => {
                    self.check_typescript(index, code);
                    self.check_mistakes(index, code);
                    self.check_callbacks(index, code);
                    self.check_response(index, code);
                    self.check_child(index, code);
                }
                Language::Rust => self.check_rust(index, code),
                Language::C | Language::Cpp => self.check_c(index, code),
            }
            if code.is_any(b"([{") {
                self.open.push(u32::try_from(index).unwrap_or(UNPAIRED));
            }
        }
    }

    /// Whether a rule could look at this token. None does for most names in a Rust file.
    fn can_start_finding(&self, index: usize, code: Code) -> bool {
        if !code.is_word() {
            return !code.is_any(b".,;:<>");
        }
        code.is_listed() || self.code(index + 1).is(b':') || !self.state.guards.is_empty()
    }

    fn check_file(&mut self) {
        match self.language {
            Language::TypeScript => {
                self.check_names();
                self.check_import_order();
            }
            Language::C | Language::Cpp => {
                self.check_header();
                self.check_includes();
            }
            Language::Rust => {}
        }
    }

    /// Whether the token is part of a test, or of a file that only tests use.
    fn is_test(&self, index: usize) -> bool {
        let holds_tests = || holds_tests(self.input.path);
        index < self.state.test_end || *self.state.holds_tests.get_or_init(holds_tests)
    }

    fn is_c(&self) -> bool {
        matches!(self.language, Language::C | Language::Cpp)
    }

    fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    fn starts_line(&self, index: usize) -> bool {
        self.tokens.get(index).is_some_and(Token::starts_line)
    }

    fn previous(&self, index: usize) -> Code {
        index
            .checked_sub(1)
            .map_or(Code::NONE, |previous| self.code(previous))
    }

    fn partner(&self, index: usize) -> Option<usize> {
        let partner = *self.partners.get(index)?;
        (partner != UNPAIRED).then_some(partner as usize)
    }

    fn enclosing(&self) -> Option<usize> {
        self.open.last().map(|&open| open as usize)
    }

    fn close_of(&self, open: usize) -> Option<usize> {
        self.partner(open).filter(|&close| close > open)
    }

    fn text(&self, index: usize) -> &str {
        let text = self
            .tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(self.input.source));
        std::str::from_utf8(text).unwrap_or_default()
    }

    fn is_followed_by_comment(&self, index: usize) -> bool {
        let start = self.tokens[index].end();
        let end = self
            .tokens
            .get(index + 1)
            .map_or(self.input.source.len(), Token::start);
        !self.input.source[start..end]
            .iter()
            .all(u8::is_ascii_whitespace)
    }

    fn is_member(&self, index: usize) -> bool {
        self.previous(index).is(b'.')
            || (self.previous(index) == Code::ARROW
                && matches!(self.language, Language::C | Language::Cpp))
    }

    fn is_key(&self, index: usize) -> bool {
        if self.language != Language::TypeScript || self.code(index) == word::DEFAULT {
            return false;
        }
        let next = self.code(index + 1);
        let is_method = next.is(b'(')
            && self
                .close_of(index + 1)
                .is_some_and(|close| self.code(close + 1).is(b':'));
        next.is_any(b":?") || is_method
    }

    fn report(&mut self, rule: Rule, index: usize, message: impl Into<Message>) {
        let offset = self.tokens.get(index).map_or(0, Token::start);
        self.findings.push(Finding::new(rule, offset, message));
    }

    /// Reports a problem along with the edits that solve it. Without edits it has no fix.
    fn report_with(
        &mut self,
        rule: Rule,
        index: usize,
        message: impl Into<Message>,
        edits: Vec<Edit>,
    ) {
        self.report(rule, index, message);
        if let Some(finding) = self.findings.last_mut() {
            finding.fix = Fix::new(edits);
        }
    }
}
