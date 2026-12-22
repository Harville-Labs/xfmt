use super::{
    head::Head,
    lex::{BLANK, CLASS, DIGIT, End, QUOTE, WORD},
    literals,
    token::Kind,
};

const LIMIT: usize = 100;
const INDENT: usize = 4;
const MAX_DEPTH: usize = 16;

/// A statement whose bytes are already what the formatter would write.
#[derive(Debug, Clone, Copy)]
pub(super) struct Canonical {
    pub(super) head: Head,
    pub(super) end_kind: End,
    /// Where the statement and any comment after it end, without the line break.
    pub(super) end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Statement,
    /// Call arguments or the bases of a class.
    Arguments,
    /// A tuple, a generator or redundant parentheses.
    Group,
    Collection,
    Parameters,
    TypeParameters,
    Index,
}

#[derive(Debug, Clone, Copy)]
struct Bracket {
    place: Place,
    close: Kind,
    /// Every element is on a line of its own.
    exploded: bool,
    annotated: bool,
    sliced: bool,
    lambdas: u8,
    commas: u32,
    /// Tokens since the last comma or colon.
    tokens: u32,
    /// Whether what came before a bracket in this element lets the bracket hug or explode.
    simple: bool,
}

impl Bracket {
    const fn at(place: Place, close: Kind) -> Self {
        Self {
            place,
            close,
            exploded: false,
            annotated: false,
            sliced: false,
            lambdas: 0,
            commas: 0,
            tokens: 0,
            simple: true,
        }
    }
}

struct Reader<'a> {
    source: &'a [u8],
    at: usize,
    line_start: usize,
    indent: usize,
    outer: [Bracket; MAX_DEPTH],
    depth: usize,
    current: Bracket,
    head: Head,
    previous: Kind,
    previous_unary: bool,
    assign_spaced: bool,
    count: u32,
    /// An exploded bracket has just closed, so little may follow it.
    after_explosion: bool,
    hug: bool,
}

/// Reads a statement that starts at `start`, `indent` columns into its line. Returns nothing
/// for a statement that has to change, and for any that this quick check does not cover.
pub(super) fn read(source: &[u8], start: usize, indent: usize, hug: bool) -> Option<Canonical> {
    let mut reader = Reader {
        source,
        at: start,
        line_start: start - indent,
        indent,
        outer: [Bracket::at(Place::Statement, Kind::End); MAX_DEPTH],
        depth: 0,
        current: Bracket::at(Place::Statement, Kind::End),
        head: Head::Expression,
        previous: Kind::End,
        previous_unary: false,
        assign_spaced: false,
        count: 0,
        after_explosion: false,
        hug,
    };
    reader.statement()
}

impl Reader<'_> {
    fn byte(&self, at: usize) -> u8 {
        self.source.get(at).copied().unwrap_or(b'\n')
    }

    fn statement(&mut self) -> Option<Canonical> {
        loop {
            let mut start = self.at;
            let mut byte = self.byte(start);
            let spaced = byte == b' ';
            if spaced {
                start += 1;
                byte = self.byte(start);
                if CLASS[usize::from(byte)] == BLANK {
                    let end = self.comment_after(start - 1)?;
                    if self.depth == 0 {
                        return self.end(end);
                    }
                    if self.previous.opens() {
                        return None;
                    }
                    self.newline(end)?;
                    continue;
                }
            }
            let class = CLASS[usize::from(byte)];
            let kind = match class {
                WORD => self.word(start)?,
                DIGIT => {
                    self.at = literals::number_end(self.source, start)?;
                    Kind::Number
                }
                QUOTE => {
                    self.at = literals::string_end(self.source, start, start)?;
                    Kind::String
                }
                _ if byte == b'\n' => {
                    if spaced {
                        return None;
                    }
                    if self.depth == 0 {
                        return self.end(start);
                    }
                    self.newline(start)?;
                    continue;
                }
                _ => {
                    let (kind, length) =
                        Kind::of_operator(byte, self.byte(start + 1), self.byte(start + 2))?;
                    self.at = start + length;
                    kind
                }
            };
            if self.space_before(kind)? != spaced && self.count > 0 {
                return None;
            }
            self.count += 1;
            if kind == Kind::Colon
                && self.depth == 0
                && self.current.annotated
                && self.head.is_compound()
            {
                return self.header_end();
            }
        }
    }

    fn word(&mut self, start: usize) -> Option<Kind> {
        let rest = &self.source[start..];
        let length = rest
            .iter()
            .position(|&byte| !matches!(CLASS[usize::from(byte)], WORD | DIGIT))
            .unwrap_or(rest.len());
        let end = start + length;
        let word = &rest[..length];
        if length <= 2 && CLASS[usize::from(self.byte(end))] == QUOTE {
            self.at = literals::string_end(self.source, start, end)?;
            return Some(Kind::String);
        }
        self.at = end;
        if self.count == 0 {
            self.head = Head::of(word);
            if matches!(self.head, Head::Match | Head::Case | Head::TypeAlias) {
                return None;
            }
        } else if self.count == 1 && self.head == Head::Async {
            self.head = Head::of(word);
        }
        Some(Kind::of_word(word))
    }

    /// Whether a token has a space before it, or nothing where the quick check gives up. It
    /// must agree with `spacing::annotate`.
    fn space_before(&mut self, kind: Kind) -> Option<bool> {
        let previous = self.previous;
        let after_operand = previous.ends_operand();
        let is_first = self.count == 0;
        if self.after_explosion
            && !(kind.closes()
                || kind == Kind::Comma
                || kind == Kind::Colon && self.depth == 0
                || kind == Kind::Arrow)
        {
            return None;
        }
        let mut unary = false;
        let spaced = match kind {
            Kind::Name | Kind::Number | Kind::String | Kind::Ellipsis => {
                if after_operand {
                    return None;
                }
                self.spaced_after()
            }
            Kind::Dot => {
                if previous == Kind::Number || self.byte(self.at).is_ascii_digit() {
                    return None;
                }
                self.head == Head::From && self.count == 1
            }
            Kind::Comma => {
                self.current.annotated = false;
                self.current.sliced = false;
                self.current.commas += 1;
                self.after_explosion = false;
                if self.current.exploded && !self.ends_line() {
                    return None;
                }
                false
            }
            Kind::CloseParen | Kind::CloseBracket | Kind::CloseBrace => {
                self.close(kind)?;
                false
            }
            Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace => return self.open(kind),
            Kind::Colon => self.colon()?,
            Kind::Assign => {
                if previous == Kind::Comma {
                    return None;
                }
                self.assign_spaced = self.spaces_assign();
                self.assign_spaced
            }
            Kind::At if is_first => {
                self.head = Head::Decorator;
                unary = true;
                false
            }
            Kind::Star if self.count == 1 && self.head == Head::Except => return None,
            Kind::Star | Kind::DoubleStar | Kind::Minus | Kind::Plus | Kind::Tilde
                if !after_operand =>
            {
                unary = true;
                self.spaced_after()
            }
            Kind::DoubleStar | Kind::Await => return None,
            Kind::Lambda => {
                self.current.lambdas += 1;
                self.current.simple = false;
                self.spaced_after()
            }
            Kind::In if previous == Kind::Comma => return None,
            Kind::And
            | Kind::Or
            | Kind::Not
            | Kind::In
            | Kind::Is
            | Kind::If
            | Kind::Else
            | Kind::For
            | Kind::As
            | Kind::From
            | Kind::Import
            | Kind::Yield
            | Kind::Async
            | Kind::Keyword => {
                self.current.simple &= is_first;
                if previous == Kind::Dot {
                    self.head == Head::From
                } else {
                    self.spaced_after()
                }
            }
            Kind::End => return None,
            Kind::Arrow => {
                self.after_explosion = false;
                true
            }
            _ => {
                self.current.simple &= kind == Kind::AugmentedAssign;
                true
            }
        };
        let spaced = if previous == Kind::Assign {
            self.assign_spaced
        } else {
            spaced
        };
        match kind {
            Kind::Comma | Kind::Colon => {
                self.current.tokens = 0;
                self.current.simple = self.depth > 0;
            }
            Kind::Assign => self.current.simple = true,
            _ => self.current.tokens += u32::from(!unary),
        }
        if self.current.sliced && self.current.tokens > 1 {
            return None;
        }
        self.previous = kind;
        self.previous_unary = unary;
        Some(spaced)
    }

    fn ends_line(&self) -> bool {
        let next = self.byte(self.at);
        next == b'\n' || next == b' ' && self.byte(self.at + 1) == b' '
    }

    fn spaced_after(&self) -> bool {
        let starts_bound = self.previous == Kind::Colon && self.current.sliced;
        !self.previous_unary
            && !starts_bound
            && !matches!(
                self.previous,
                Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace | Kind::Dot | Kind::End
            )
    }

    fn spaces_assign(&self) -> bool {
        self.current.lambdas == 0
            && match self.current.place {
                Place::Statement | Place::TypeParameters => true,
                Place::Parameters => self.current.annotated,
                _ => false,
            }
    }

    fn colon(&mut self) -> Option<bool> {
        let previous = self.previous;
        let bracket = &mut self.current;
        if bracket.lambdas > 0 {
            bracket.lambdas -= 1;
            return (self.source.get(self.at + 1) != Some(&b'(')).then_some(false);
        }
        bracket.annotated = true;
        if bracket.place != Place::Index {
            return (previous != Kind::Comma || self.depth > 0).then_some(false);
        }
        if bracket.tokens > 1 {
            return None;
        }
        bracket.sliced = true;
        Some(previous == Kind::Comma)
    }

    fn open(&mut self, kind: Kind) -> Option<bool> {
        let after_operand = self.previous.ends_operand();
        let is_statement = self.depth == 0;
        let has_parameters = matches!(self.head, Head::Def | Head::Class);
        let spaced = !after_operand && self.spaced_after();
        let spaced = if self.previous == Kind::Assign {
            self.assign_spaced
        } else {
            spaced
        };
        let (place, close) = match kind {
            Kind::OpenBracket if has_parameters && is_statement => {
                (Place::TypeParameters, Kind::CloseBracket)
            }
            Kind::OpenBracket if after_operand => (Place::Index, Kind::CloseBracket),
            Kind::OpenBracket => (Place::Collection, Kind::CloseBracket),
            Kind::OpenBrace if after_operand => return None,
            Kind::OpenBrace => (Place::Collection, Kind::CloseBrace),
            _ if self.head == Head::Def && is_statement => (Place::Parameters, Kind::CloseParen),
            _ if after_operand => (Place::Arguments, Kind::CloseParen),
            _ => (Place::Group, Kind::CloseParen),
        };
        if place == Place::Group {
            let imports = self.previous == Kind::Import && self.head == Head::From;
            let explodes = self.byte(self.at) == b'\n';
            let is_redundant = is_statement || self.previous == Kind::OpenParen;
            if is_redundant && !(imports && explodes) {
                return None;
            }
            self.current.simple |= imports;
        }
        self.current.tokens += 2;
        if self.current.sliced || self.depth == MAX_DEPTH {
            return None;
        }
        self.outer[self.depth] = self.current;
        self.depth += 1;
        self.current = Bracket::at(place, close);
        self.previous = kind;
        self.previous_unary = false;
        Some(spaced)
    }

    fn close(&mut self, kind: Kind) -> Option<()> {
        let closed = self.current;
        if closed.close != kind {
            return None;
        }
        let trails_comma = self.previous == Kind::Comma;
        let is_single_tuple = closed.place == Place::Group && closed.commas == 1;
        if trails_comma != (closed.exploded || is_single_tuple && trails_comma) {
            return None;
        }
        if self.head == Head::Class && self.previous == Kind::OpenParen {
            return None;
        }
        if self.after_explosion && closed.commas > 0 {
            return None;
        }
        self.depth -= 1;
        self.current = self.outer[self.depth];
        self.after_explosion |= closed.exploded;
        self.current.simple = false;
        Some(())
    }

    /// Moves to the next line inside brackets. Only a bracket with one element per line, each
    /// followed by a comma, is covered.
    fn newline(&mut self, end: usize) -> Option<()> {
        if end - self.line_start > LIMIT {
            return None;
        }
        if self.previous.opens() && !self.current.exploded {
            self.explode()?;
        } else if self.previous != Kind::Comma || !self.current.exploded {
            return None;
        }
        self.next_line(end)
    }

    /// Checks that a bracket at the end of its line may have its elements on lines of their
    /// own: everything around it on this line has to stay as it is.
    fn explode(&mut self) -> Option<()> {
        let mut inner = self.current;
        for outer in self.outer[..self.depth].iter().rev() {
            if !outer.simple {
                return None;
            }
            if outer.place == Place::Statement || outer.exploded {
                break;
            }
            let hugs = matches!(outer.place, Place::Arguments | Place::Collection)
                && outer.commas == 0
                && !outer.annotated
                && inner.place != Place::Index;
            if !hugs || !self.hug {
                return None;
            }
            inner = *outer;
        }
        self.current.exploded = true;
        self.indent += INDENT;
        Some(())
    }

    fn next_line(&mut self, end: usize) -> Option<()> {
        let mut start = end + 1;
        loop {
            let rest = &self.source[start.min(self.source.len())..];
            let blanks = rest.iter().position(|&byte| byte != b' ')?;
            self.line_start = start;
            self.at = start + blanks;
            let byte = rest[blanks];
            if byte == b'#' {
                if blanks != self.indent || self.previous.opens() {
                    return None;
                }
                let end = self.comment_end(self.at)?;
                if end - start > LIMIT {
                    return None;
                }
                start = end + 1;
                continue;
            }
            if matches!(byte, b')' | b']' | b'}') {
                self.indent -= INDENT;
                if self.previous != Kind::Comma {
                    return None;
                }
            }
            return (blanks == self.indent && byte != b'\n').then_some(());
        }
    }

    /// Returns where a comment ends if it needs no change.
    fn comment_end(&self, start: usize) -> Option<usize> {
        let rest = &self.source[start..];
        let length = memchr::memchr(b'\n', rest).unwrap_or(rest.len());
        let is_tidy = length == 1
            || matches!(rest[1], b' ' | b'#' | b'!' | b':' | b'\'' | b'|')
                && CLASS[usize::from(rest[length - 1])] != BLANK;
        is_tidy.then_some(start + length)
    }

    /// Returns where a comment after two spaces ends.
    fn comment_after(&self, gap: usize) -> Option<usize> {
        if self.byte(gap + 1) != b' ' || self.byte(gap + 2) != b'#' {
            return None;
        }
        self.comment_end(gap + 2)
    }

    fn header_end(&mut self) -> Option<Canonical> {
        let mut end = self.at;
        if self.byte(end) == b' ' {
            end = self.comment_after(end)?;
        } else if self.byte(end) != b'\n' {
            return None;
        }
        if matches!(self.head, Head::Def | Head::Class) {
            let rest = &self.source[end..];
            let next = rest.iter().find(|byte| !byte.is_ascii_whitespace());
            if next == Some(&b'.') {
                return None;
            }
        }
        self.finish(end, End::Header)
    }

    fn end(&mut self, end: usize) -> Option<Canonical> {
        if self.head.is_compound() || self.previous == Kind::Comma {
            return None;
        }
        self.finish(end, End::Newline)
    }

    fn finish(&self, end: usize, end_kind: End) -> Option<Canonical> {
        let is_string = self.count == 1 && self.previous == Kind::String;
        (end - self.line_start <= LIMIT && !is_string).then_some(Canonical {
            head: self.head,
            end_kind,
            end,
        })
    }
}
