mod archives;
mod blocks;
mod calls;
mod checks;
mod conditions;
mod definitions;
mod errors;
mod expression;
mod formats;
mod handlers;
mod imports;
mod limits;
mod literals;
mod loops;
mod names;
mod order;
mod outline;
mod processes;
mod report;
mod signatures;
mod sorted;
mod sorting;
mod statement;
mod stdlib;
mod strict;
mod unions;
mod unused;

pub use self::stdlib::is_standard as is_standard_module;
use std::path::Path;

use crate::{
    Finding, Limits, Message, Rule,
    code::Code,
    fix::{Edit, Fix},
    interner::Interner,
    place::Place,
    project::{Project, oldest_for_script},
    text::Text,
    token::{Token, Tokens},
};

use self::{
    blocks::{Block, BlockKind, Guarded},
    conditions::Condition,
    expression::Frame,
    formats::Splice,
    imports::ImportStatement,
    literals::Key,
    names::Names,
    outline::Brackets,
    unions::Unions,
};

#[derive(Default)]
pub(crate) struct Python {
    pub(crate) limits: Limits,
    pub(crate) requires_types: bool,
    names: Names,
    brackets: Brackets,
    frames: Vec<Frame>,
    blocks: Vec<Block>,
    keys: Vec<Key>,
    parameter_tokens: Vec<usize>,
    imports: Vec<ImportStatement>,
    pub(crate) project: Project,
    conditions: Vec<Condition>,
    splices: Vec<Splice>,
}

struct Analysis<'a> {
    limits: Limits,
    requires_types: bool,
    lines: usize,
    is_test_code: bool,
    /// Whether the name `requests` can be the library, once a call has asked.
    imports_requests: Option<bool>,
    path: &'a Path,
    source: &'a [u8],
    layout: Text<'a>,
    tokens: &'a [Token],
    interner: &'a mut Interner,
    findings: &'a mut Vec<Finding>,
    names: &'a mut Names,
    brackets: &'a mut Brackets,
    frames: &'a mut Vec<Frame>,
    blocks: &'a mut Vec<Block>,
    keys: &'a mut Vec<Key>,
    parameter_tokens: &'a mut Vec<usize>,
    imports: &'a mut Vec<ImportStatement>,
    project: &'a mut Project,
    conditions: &'a mut Vec<Condition>,
    splices: &'a mut Vec<Splice>,
    is_package_init: bool,
    is_stub: bool,
    is_unsure: bool,
    hides_names: bool,
    has_star_import: bool,
    has_open_exports: bool,
    reads_names_by_text: bool,
    yields: usize,
    next_block: u32,
    is_overload: bool,
    /// Whether a framework calls the function below, as with `@app.command()`.
    is_registered: bool,
    closed_try: Option<Guarded>,
    follows_handler: bool,
    /// Where a handler starts that another rule already reports for hiding every error.
    hidden_errors: Vec<usize>,
    /// The oldest minor version of Python 3 that the project runs on, once a rule has asked.
    oldest_python: Option<Option<u32>>,
    unions: Unions,
    /// Whether the file asks if `tarfile` has filters, once a call has asked.
    asks_for_filters: Option<bool>,
    imports_functools: bool,
    /// Which of `run` and `call` are those of `subprocess`.
    imported_processes: Vec<Code>,
    /// The decorator above the next function that caches its results.
    cache: Option<usize>,
}

impl Python {
    pub(crate) fn check(
        &mut self,
        path: &Path,
        text: Text,
        tokens: &mut Tokens,
        findings: &mut Vec<Finding>,
    ) {
        let hides =
            |finding: &&Finding| matches!(finding.rule, Rule::SwallowedError | Rule::HiddenFailure);
        let mut hidden_errors: Vec<_> = findings
            .iter()
            .filter(hides)
            .map(|finding| finding.offset)
            .collect();
        hidden_errors.sort_unstable();
        self.names.clear(tokens.interner.code_count());
        self.brackets.clear(tokens.list.len());
        self.keys.clear();
        self.parameter_tokens.clear();
        self.imports.clear();
        self.conditions.clear();
        self.splices.clear();
        self.blocks.clear();
        self.blocks.push(Block::module());
        let mut analysis = Analysis {
            limits: self.limits,
            requires_types: self.requires_types,
            lines: 0,
            is_test_code: Place::of(path).holds_test_code,
            imports_requests: None,
            path,
            source: text.source,
            layout: text,
            tokens: &tokens.list,
            interner: &mut tokens.interner,
            findings,
            names: &mut self.names,
            brackets: &mut self.brackets,
            frames: &mut self.frames,
            blocks: &mut self.blocks,
            keys: &mut self.keys,
            parameter_tokens: &mut self.parameter_tokens,
            imports: &mut self.imports,
            project: &mut self.project,
            conditions: &mut self.conditions,
            splices: &mut self.splices,
            is_package_init: path.file_stem().is_some_and(|stem| stem == "__init__"),
            is_stub: path.extension().is_some_and(|extension| extension == "pyi"),
            is_unsure: tokens.has_unread_code,
            hides_names: false,
            has_star_import: false,
            has_open_exports: false,
            reads_names_by_text: false,
            yields: 0,
            next_block: 1,
            is_overload: false,
            is_registered: false,
            closed_try: None,
            follows_handler: false,
            hidden_errors,
            oldest_python: None,
            unions: Unions::default(),
            asks_for_filters: None,
            imports_functools: false,
            imported_processes: Vec::new(),
            cache: None,
        };
        analysis.run();
    }
}

impl Analysis<'_> {
    fn run(&mut self) {
        let already_found = self.findings.len();
        let mut at = 0;
        while at < self.tokens.len() {
            let token = self.tokens[at];
            if token.starts_line() {
                self.close_blocks(token.indent(self.source));
            }
            let outline = self.brackets.outline(self.tokens, at);
            if !outline.is_balanced {
                self.is_unsure = true;
                break;
            }
            self.lines += usize::from(token.starts_line());
            at = self.statement(at, &outline);
        }
        self.close_blocks(0);
        self.close_module();
        if self.is_unsure {
            self.keep_sizes_since(already_found);
            return;
        }
        self.names.resolve();
        self.report_names();
        self.report_splices();
        self.check_import_order();
    }

    fn keep_sizes_since(&mut self, start: usize) {
        let mut index = 0;
        self.findings.retain(|finding| {
            index += 1;
            index <= start
                || matches!(
                    finding.rule,
                    Rule::Nesting | Rule::FunctionLength | Rule::ParameterCount
                )
        });
    }

    fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    fn text(&self, index: usize) -> &str {
        let text = self
            .tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(self.source));
        std::str::from_utf8(text).unwrap_or_default()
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

    /// The oldest Python that the file has to run on, as in the 10 of 3.10.
    fn oldest_python(&mut self) -> Option<u32> {
        if let Some(known) = self.oldest_python {
            return known;
        }
        let oldest =
            oldest_for_script(self.source).or_else(|| self.project.oldest_python(self.path));
        self.oldest_python = Some(oldest);
        oldest
    }

    fn block(&self) -> &Block {
        &self.blocks[self.blocks.len() - 1]
    }

    fn block_id(&self) -> u32 {
        self.block().id
    }

    fn open_block(&mut self, kind: BlockKind, header: usize) {
        let indent = self.tokens[header].indent(self.source);
        let block = self
            .block()
            .child(kind, indent, self.next_block, self.blocks.len());
        self.next_block += 1;
        self.blocks.push(block);
    }
}
