use crate::{
    code::{Code, word},
    token::Token,
};

use super::{
    Script, Spots, code_at,
    links::{Kind, LinkKind, Links, Moment},
    names::{Names, name_hash, short},
};

/// Decorators that leave a function to be called by its name.
const PLAIN_DECORATORS: &[&[u8]] = &[
    b"dataclass",
    b"dataclasses",
    b"contextmanager",
    b"asynccontextmanager",
    b"contextlib",
    b"functools",
    b"lru_cache",
    b"cache",
    b"cached_property",
    b"wraps",
    b"total_ordering",
    b"final",
    b"runtime_checkable",
    b"staticmethod",
    b"classmethod",
    b"property",
];

/// Classes to inherit from that don't keep a list of their children.
const PLAIN_BASES: &[&[u8]] = &[
    b"ABC",
    b"BaseModel",
    b"Enum",
    b"Exception",
    b"Generic",
    b"IntEnum",
    b"NamedTuple",
    b"Protocol",
    b"RuntimeError",
    b"StrEnum",
    b"TypedDict",
    b"ValueError",
    b"object",
    b"str",
];

/// Words in a condition that choose between modules that may not be there.
const CHOOSING: &[&[u8]] = &[
    b"ImportError",
    b"ModuleNotFoundError",
    b"exists",
    b"is_file",
    b"isfile",
    b"TYPE_CHECKING",
    b"version_info",
    b"platform",
    b"find_spec",
    b"suppress",
];

/// An indented block that is still open.
struct Block {
    indent: usize,
    /// It is the body of a function or a class.
    is_scope: bool,
    /// It is the body of a class that nothing else can have made plans for.
    is_plain_class: bool,
    is_optional: bool,
    /// When the code in it runs, if that isn't when the code around it does.
    moment: Option<Moment>,
    definition: Option<(usize, Kind)>,
}

/// Reads what a Python module imports and defines.
pub(super) struct Reader<'a> {
    script: Script<'a>,
    tokens: &'a [Token],
    names: &'a Names,
    spots: Spots<'a>,
    links: &'a mut Links,
    blocks: Vec<Block>,
    /// How many of them are bodies of functions and classes.
    scopes: usize,
    /// Where a constant is set at the top level, until the next statement.
    constant: Option<usize>,
    /// Whether the block that closed last was optional, which its `else` then is too.
    closed_optional: bool,
    decorators_are_plain: bool,
}

impl<'a> Reader<'a> {
    pub(super) fn new(
        script: Script<'a>,
        tokens: &'a [Token],
        names: &'a Names,
        links: &'a mut Links,
    ) -> Self {
        Self {
            script,
            tokens,
            names,
            spots: Spots::new(script.source, script.start),
            links,
            blocks: Vec::new(),
            scopes: 0,
            constant: None,
            closed_optional: false,
            decorators_are_plain: true,
        }
    }

    pub(super) fn read(mut self) {
        let mut depth = 0usize;
        let getattr = name_hash(b"__getattr__");
        for index in 0..self.tokens.len() {
            let token = self.tokens[index];
            let code = token.code();
            if depth == 0 {
                let starts_line = token.starts_line();
                if starts_line {
                    self.line(index, code);
                }
                if code == word::IMPORT || code == word::FROM {
                    let before = self.before(index);
                    if starts_line || before.is_any(b";:") {
                        self.import(index);
                    }
                }
            }
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.saturating_sub(1);
            } else if code.is_word() {
                if !self.is_in_scope() {
                    self.links.exports.push(self.hash(index));
                    self.links.has_open_exports |= self.hash(index) == getattr;
                }
                self.links.has_open_exports |= matches!(code, word::GLOBALS | word::EXEC)
                    || (code == word::VARS && self.code(index + 1).is(b'('));
            }
        }
        self.close(0, self.tokens.len());
        self.links.unused.sort_unstable_by_key(|found| found.spot);
        self.links.exports.sort_unstable();
        self.links.exports.dedup();
    }

    fn code(&self, index: usize) -> Code {
        code_at(self.tokens, index)
    }

    fn before(&self, index: usize) -> Code {
        index
            .checked_sub(1)
            .map_or(Code::NONE, |index| self.code(index))
    }

    fn text(&self, index: usize) -> &'a [u8] {
        let token = self.tokens.get(index);
        token.map_or(b"", |token| token.text(self.script.source))
    }

    fn hash(&self, index: usize) -> u32 {
        short(self.names.of(self.code(index)).hash)
    }

    fn is_in_scope(&self) -> bool {
        self.scopes > 0
    }

    fn close(&mut self, indent: usize, end: usize) {
        self.closed_optional = false;
        while self
            .blocks
            .last()
            .is_some_and(|block| indent <= block.indent)
        {
            if let Some(block) = self.blocks.pop() {
                self.closed_optional = block.is_optional;
                self.scopes -= usize::from(block.is_scope);
                if let Some((name, kind)) = block.definition {
                    self.finish(name, kind, end);
                }
            }
        }
        if let Some(name) = self.constant.take() {
            self.finish(name, Kind::Constant, end);
        }
    }

    fn line(&mut self, index: usize, code: Code) {
        let indent = self.tokens[index].indent(self.script.source);
        self.close(indent, index);
        if code.is(b'@') {
            let name = self.text(index + 1);
            self.decorators_are_plain &= PLAIN_DECORATORS.contains(&name);
            return;
        }
        let mut block = Block {
            indent,
            is_scope: false,
            is_plain_class: false,
            is_optional: false,
            moment: None,
            definition: None,
        };
        match code {
            word::DEF | word::CLASS | word::ASYNC => {
                let keyword = index + usize::from(code == word::ASYNC);
                if !matches!(self.code(keyword), word::DEF | word::CLASS) {
                    return;
                }
                block.is_scope = true;
                block.moment = (code != word::CLASS).then_some(Moment::Later);
                if !self.is_in_scope() {
                    self.links.exports.push(self.hash(keyword + 1));
                }
                let is_plain = self.decorators_are_plain;
                if code == word::CLASS {
                    let has_plain_bases = self.has_plain_bases(keyword + 2);
                    block.is_plain_class = has_plain_bases;
                    if is_plain && has_plain_bases && !self.is_in_scope() {
                        block.definition = Some((keyword + 1, Kind::Class));
                    }
                } else if is_plain && self.can_define_function(keyword + 1) {
                    block.definition = Some((keyword + 1, Kind::Function));
                }
                self.links.has_open_exports |=
                    !self.is_in_scope() && self.text(keyword + 1) == b"__getattr__";
            }
            word::TRY | word::EXCEPT => block.is_optional = true,
            word::IF | word::ELIF | word::WITH => {
                block.is_optional =
                    self.closed_optional && code == word::ELIF || self.chooses(index);
                block.moment = self.is_for_type_checkers(index).then_some(Moment::Never);
            }
            word::ELSE => block.is_optional = self.closed_optional,
            word::GLOBAL => {
                let names =
                    (index + 1..self.tokens.len()).take_while(|&at| !self.tokens[at].starts_line());
                for at in names {
                    self.links.exports.push(self.hash(at));
                }
                return;
            }
            _ => {
                if indent == 0 && self.sets_constant(index) {
                    self.constant = Some(index);
                }
                self.decorators_are_plain = true;
                return;
            }
        }
        self.decorators_are_plain = true;
        self.scopes += usize::from(block.is_scope);
        self.blocks.push(block);
    }

    fn sets_constant(&self, index: usize) -> bool {
        let name = self.text(index);
        let is_constant = name.starts_with(b"_") || !name.iter().any(u8::is_ascii_lowercase);
        let is_set = self.code(index + 1).is_any(b"=:");
        is_set && is_constant && self.is_own_name(index)
    }

    /// Whether a name says something about the code, and isn't one that Python looks for.
    fn is_own_name(&self, index: usize) -> bool {
        let name = self.text(index);
        let code = self.code(index);
        code.is_word() && !code.is_listed() && !name.starts_with(b"__") && name.len() > 1
    }

    /// Whether only its name leads to a function: it is at the top level, or a private method of
    /// a class that inherits nothing.
    fn can_define_function(&self, name: usize) -> bool {
        let text = self.text(name);
        let is_found_by_name = [&b"test"[..], b"pytest_", b"setup", b"teardown"]
            .iter()
            .any(|start| text.starts_with(start));
        if !self.is_own_name(name) || is_found_by_name {
            return false;
        }
        match self.blocks.last() {
            None => true,
            Some(outer) => outer.is_plain_class && self.blocks.len() == 1 && text.starts_with(b"_"),
        }
    }

    fn has_plain_bases(&self, open: usize) -> bool {
        if !self.code(open).is(b'(') {
            return true;
        }
        let bases = (open + 1..self.tokens.len()).take_while(|&at| !self.code(at).is(b')'));
        let mut depth = 0usize;
        for at in bases {
            let code = self.code(at);
            if code.is(b'[') {
                depth += 1;
            } else if code.is(b']') {
                depth = depth.saturating_sub(1);
            } else if code.is(b'=')
                || depth == 0 && code.is_word() && !PLAIN_BASES.contains(&self.text(at))
            {
                return false;
            }
        }
        true
    }

    /// Whether a line is `if TYPE_CHECKING:`, perhaps with the module in front.
    fn is_for_type_checkers(&self, index: usize) -> bool {
        let last = index + if self.code(index + 2).is(b'.') { 3 } else { 1 };
        self.text(last) == b"TYPE_CHECKING" && self.code(last + 1).is(b':')
    }

    fn moment(&self) -> Moment {
        let moments = || self.blocks.iter().filter_map(|block| block.moment);
        if moments().any(|moment| moment == Moment::Never) {
            Moment::Never
        } else {
            moments().next().unwrap_or(Moment::Start)
        }
    }

    /// Whether a condition asks which modules there are.
    fn chooses(&self, index: usize) -> bool {
        let line = (index + 1..self.tokens.len()).take_while(|&at| !self.tokens[at].starts_line());
        line.take(24).any(|at| CHOOSING.contains(&self.text(at)))
    }

    /// Whether a value comes from calling the result of a call, as in `register(a)(b)`.
    fn is_registered(&self, name: usize, end: usize) -> bool {
        (name..end).any(|at| self.code(at).is(b')') && self.code(at + 1).is(b'('))
    }

    fn finish(&mut self, name: usize, kind: Kind, end: usize) {
        if kind == Kind::Constant && self.is_registered(name, end) {
            return;
        }
        if self.names.are_all_within(self.code(name), name, end) {
            let spot = self.spots.locate(self.tokens[name].start());
            let text = self.text(name);
            let is_public = !text.starts_with(b"_");
            self.links.leave_unused(spot, text, kind, is_public);
        }
    }

    fn import(&mut self, index: usize) {
        let is_optional = self.blocks.iter().any(|block| block.is_optional);
        let moment = self.moment();
        let mut at = index + 1;
        let is_from = self.code(index) == word::FROM;
        loop {
            let first = at;
            while self.code(at).is(b'.')
                || (self.code(at).is_word()
                    && !matches!(self.code(at), word::IMPORT | word::AS)
                    && !(at > first && self.tokens[at].starts_line()))
            {
                at += 1;
            }
            if at == first {
                return;
            }
            let start = self.tokens[first].start();
            let written = &self.script.source[start..self.tokens[at - 1].end()];
            let module = String::from_utf8_lossy(written);
            let module = module.chars().filter(|letter| !letter.is_whitespace());
            let spot = self.spots.locate(start);
            if is_from {
                let is_everything = self.code(at + 1).is(b'*');
                let kind = if is_everything {
                    LinkKind::Everything
                } else {
                    LinkKind::Names
                };
                self.links.add(spot, kind, module, is_optional, moment);
                if self.code(at) == word::IMPORT && !is_everything {
                    self.imported_names(at + 1);
                }
                return;
            }
            self.links
                .add(spot, LinkKind::Module, module, is_optional, moment);
            if self.code(at) == word::AS {
                at += 2;
            }
            if !self.code(at).is(b',') {
                return;
            }
            at += 1;
        }
    }

    fn imported_names(&mut self, from: usize) {
        let has_parentheses = self.code(from).is(b'(');
        let mut at = from + usize::from(has_parentheses);
        while self.code(at).is_word() && (has_parentheses || !self.tokens[at].starts_line()) {
            let spot = self.spots.locate(self.tokens[at].start());
            self.links.want(spot, self.hash(at), self.text(at));
            at += if self.code(at + 1) == word::AS { 3 } else { 1 };
            if !self.code(at).is(b',') {
                return;
            }
            at += 1;
        }
    }
}
