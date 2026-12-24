//! What a Go file says about the fields that only its package can use.

use crate::{
    code::{Code, word},
    token::Token,
};

use super::{
    Script, Spot, Spots, code_at, cut,
    names::{Names, short},
};

/// Functions that look at every field of a value.
const COMPARE: &[&[u8]] = &[
    b"DeepEqual",
    b"Diff",
    b"Dump",
    b"Equal",
    b"EqualValues",
    b"Equalf",
    b"Exactly",
    b"Sdump",
];
const BUILT_IN: &[&[u8]] = &[
    b"any", b"bool", b"byte", b"error", b"int", b"int16", b"int32", b"int64", b"int8", b"rune",
    b"string", b"struct", b"uint", b"uint16", b"uint32", b"uint64", b"uint8", b"uintptr",
];

/// A field in lower case that its file doesn't read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub spot: Spot,
    pub name: u32,
    pub text: Box<str>,
    /// The struct that has it.
    pub holder: u32,
}

/// Names are hashes, and each list is sorted.
#[derive(Debug, Clone, Default)]
pub struct Fields {
    pub declared: Vec<Field>,
    /// The names after a dot, apart from those that are only set.
    pub read: Vec<u32>,
    /// The names that get a value, as in `a.name = 1` or `T{name: 1}`.
    pub set: Vec<u32>,
    /// The names that may convert a value, or be a struct whose fields are filled by their order.
    pub rebuilt: Vec<u32>,
    /// The names that the file only uses for a pointer, as in `*T`, `&T{}` or `new(T)`.
    pub pointed: Vec<u32>,
    pub types: Vec<u32>,
    /// The names whose value is copied through a pointer, as in `a := *name`.
    pub copied: Vec<u32>,
    /// Whether the file can reach memory without the names of fields.
    pub is_unsafe: bool,
    /// Whether the file compares or prints whole values.
    pub compares: bool,
}

impl Fields {
    pub(super) fn cut(&mut self) {
        cut(&mut self.declared);
        for list in self.lists() {
            list.sort_unstable();
            list.dedup();
            cut(list);
        }
    }

    fn lists(&mut self) -> [&mut Vec<u32>; 6] {
        [
            &mut self.read,
            &mut self.set,
            &mut self.rebuilt,
            &mut self.pointed,
            &mut self.types,
            &mut self.copied,
        ]
    }
}

/// What a file does with one word, as bits, and how often the word stands for a pointer.
#[derive(Clone, Copy, Default)]
struct Mark {
    uses: u8,
    pointed: u32,
}

const READ: u8 = 1;
const SET: u8 = 2;
const REBUILT: u8 = 4;
const TYPE: u8 = 8;
const COPIED: u8 = 16;

pub(super) struct Reader<'a> {
    script: Script<'a>,
    tokens: &'a [Token],
    names: &'a Names,
    fields: &'a mut Fields,
    spots: Spots<'a>,
    /// What the file does with each word, by its code.
    marks: Vec<Mark>,
    /// Where the last struct ends, as another type inside it isn't read.
    end: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(
        script: Script<'a>,
        tokens: &'a [Token],
        names: &'a Names,
        fields: &'a mut Fields,
    ) -> Self {
        Self {
            script,
            tokens,
            names,
            fields,
            spots: Spots::new(script.source, script.start),
            marks: Vec::new(),
            end: 0,
        }
    }

    pub(super) fn read(mut self) {
        for index in 0..self.tokens.len() {
            let code = self.code(index);
            if code.is_word() {
                self.word(index, code);
            } else if code.is_string() {
                self.string(index);
            }
        }
        for (code, mark) in (0..).zip(std::mem::take(&mut self.marks)) {
            if mark.uses == 0 && mark.pointed == 0 {
                continue;
            }
            let name = self.names.of(Code(code));
            let hash = short(name.hash);
            let lists = [
                (READ, &mut self.fields.read),
                (SET, &mut self.fields.set),
                (REBUILT, &mut self.fields.rebuilt),
                (TYPE, &mut self.fields.types),
                (COPIED, &mut self.fields.copied),
            ];
            for (_, list) in lists.into_iter().filter(|(bit, _)| mark.uses & bit != 0) {
                list.push(hash);
            }
            if name.count == mark.pointed {
                self.fields.pointed.push(hash);
            }
        }
        self.fields.read.sort_unstable();
        let read = &self.fields.read;
        self.fields
            .declared
            .retain(|field| read.binary_search(&field.name).is_err());
    }

    fn code(&self, index: usize) -> Code {
        code_at(self.tokens, index)
    }

    fn before(&self, index: usize) -> Code {
        index.checked_sub(1).map_or(Code::NONE, |at| self.code(at))
    }

    fn text(&self, index: usize) -> &'a [u8] {
        let token = self.tokens.get(index);
        token.map_or(b"", |token| token.text(self.script.source))
    }

    fn hash(&self, code: Code) -> u32 {
        short(self.names.of(code).hash)
    }

    fn is_lower(&self, index: usize) -> bool {
        let first = self.text(index).first();
        first.is_some_and(|first| !first.is_ascii_uppercase())
    }

    fn marked(&mut self, code: Code) -> &mut Mark {
        let index = code.0 as usize;
        if index >= self.marks.len() {
            self.marks.resize(index + 1, Mark::default());
        }
        &mut self.marks[index]
    }

    fn mark(&mut self, code: Code, uses: u8) {
        self.marked(code).uses |= uses;
    }

    fn word(&mut self, index: usize, code: Code) {
        let (before, after) = (self.before(index), self.code(index + 1));
        if before.is(b'.') {
            if self.is_lower(index) {
                self.mark(code, if after.is(b'=') { SET } else { READ });
            } else {
                self.fields.compares |= COMPARE.contains(&self.text(index));
            }
        }
        if after.is(b':')
            && (before.is_any(b"{,") || self.starts_line(index))
            && self.is_lower(index)
        {
            self.mark(code, SET);
        }
        if after.is(b'(') && before != word::FUNC && !before.is(b'.') {
            self.mark(code, REBUILT);
        }
        if before.is(b'*') {
            self.star(index, code);
        }
        if self.fills_by_order(index) {
            self.mark(code, REBUILT);
        }
        if after.is(b'{') && before.is(b'&') {
            self.marked(code).pointed += 1;
        }
        if before.is(b'(') && index >= 2 && self.code(index - 2) == word::NEW && after.is(b')') {
            self.marked(code).pointed += 1;
        }
        if index >= self.end
            && (before == word::TYPE || (self.starts_line(index) && after == word::STRUCT))
        {
            self.declaration(index, code);
        }
        self.fields.is_unsafe |= code == word::UNSAFE;
    }

    /// Whether values may follow a name without the names of their fields, as in `T{1, 2}`. A
    /// collection leaves out the type of its elements, and so does a type with parameters.
    fn fills_by_order(&self, index: usize) -> bool {
        let (before, after) = (self.before(index), self.code(index + 1));
        let is_element =
            before.is(b']') || (before.is(b'*') && index >= 2 && self.code(index - 2).is(b']'));
        if after.is(b'[') {
            return is_element || !(before.is(b'*') || matches!(before, word::TYPE | word::FUNC));
        }
        let touches = self
            .tokens
            .get(index..index + 2)
            .is_some_and(|pair| pair[0].end() == pair[1].start());
        let first = self.code(index + 2);
        let is_named = first.is(b'}') || (first.is_word() && self.code(index + 3).is(b':'));
        after.is(b'{') && touches && (is_element || !is_named)
    }

    fn starts_line(&self, index: usize) -> bool {
        self.tokens.get(index).is_none_or(Token::starts_line)
    }

    fn string(&mut self, index: usize) {
        let text = self.text(index);
        self.fields.is_unsafe |= matches!(text, b"\"C\"" | b"\"unsafe\"");
        self.fields.compares |= memchr::memchr_iter(b'%', text)
            .any(|at| matches!(text.get(at + 1..at + 3), Some(b"+v" | b"#v")));
    }

    /// Reads `*name`, which is a type or the value behind a pointer.
    fn star(&mut self, index: usize, code: Code) {
        self.marked(code).pointed += 1;
        if self.code(index + 1).is(b')') && self.code(index + 2).is(b'(') {
            self.mark(code, REBUILT);
        }
        let before = index.checked_sub(2).map_or(Code::NONE, |at| self.code(at));
        let is_value = before.is_any(b"=(,:{")
            || matches!(
                before,
                Code::WALRUS | Code::EQUAL | Code::NOT_EQUAL | word::RETURN
            );
        if is_value && !BUILT_IN.contains(&self.text(index)) {
            let is_dotted = self.code(index + 1).is(b'.');
            let of_package = self
                .text(index + 2)
                .first()
                .is_some_and(u8::is_ascii_uppercase);
            if !(is_dotted && of_package) {
                self.mark(code, COPIED);
            }
        }
    }

    fn declaration(&mut self, name: usize, code: Code) {
        self.mark(code, TYPE);
        let mut at = name + 1;
        if self.code(at).is(b'[') {
            at = self.close_of(at) + 1;
            self.end = at;
        }
        if self.code(at) != word::STRUCT {
            if self.code(at).is_word() {
                self.mark(self.code(at), REBUILT);
            }
            return;
        }
        self.marked(code).pointed += 1;
        if self.code(at + 1).is(b'{') {
            self.members(at + 1, self.hash(code));
        }
    }

    fn close_of(&self, open: usize) -> usize {
        let mut depth = 0usize;
        for index in open..self.tokens.len() {
            let code = self.code(index);
            depth += usize::from(code.opens());
            if code.closes() {
                depth -= 1;
                if depth == 0 {
                    return index;
                }
            }
        }
        self.tokens.len()
    }

    /// Notes the fields between the brackets of a struct.
    fn members(&mut self, open: usize, holder: u32) {
        let close = self.close_of(open);
        self.end = close;
        let mut start = open + 1;
        while start < close {
            let mut end = start;
            let mut depth = 0usize;
            loop {
                let code = self.code(end);
                depth += usize::from(code.opens());
                depth = depth.saturating_sub(usize::from(code.closes()));
                end += 1;
                let ends = self.starts_line(end) || self.code(end).is(b';');
                if end >= close || (depth == 0 && ends) {
                    break;
                }
            }
            self.member(start, end, holder);
            start = end + usize::from(self.code(end).is(b';'));
        }
    }

    fn member(&mut self, start: usize, end: usize, holder: u32) {
        let has_tag = self.code(end - 1).is_string();
        let mut names = vec![start];
        while let Some(&last) = names.last()
            && self.code(last + 1).is(b',')
        {
            names.push(last + 2);
        }
        let of = names.last().map_or(end, |last| last + 1);
        let is_embedded = of >= end
            || !self.code(start).is_word()
            || self.code(of).is(b'.')
            || (self.code(of).is(b'[') && self.close_of(of) + 1 >= end);
        let marks = self.code(of).is(b'[') && self.text(of + 1) == b"0"
            || self.code(of) == word::STRUCT
                && self.code(of + 1).is(b'{')
                && self.code(of + 2).is(b'}');
        if has_tag || is_embedded || marks {
            return;
        }
        for name in names {
            let text = self.text(name);
            let is_own = text.first().is_some_and(u8::is_ascii_lowercase)
                && text != b"noCopy"
                && !text.starts_with(b"pad");
            if is_own && self.code(name).is_word() {
                self.fields.declared.push(Field {
                    spot: self.spots.locate(self.tokens[name].start()),
                    name: self.hash(self.code(name)),
                    text: String::from_utf8_lossy(text).into(),
                    holder,
                });
            }
        }
    }
}
