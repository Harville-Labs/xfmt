use super::{
    head::Head,
    lex::{BLANK, CLASS, DIGIT, End, QUOTE, WORD},
    literals,
    token::Kind,
    words::Word,
};

const LIMIT: usize = 100;
const INDENT: usize = 4;
const MAX_DEPTH: usize = 16;

/// A statement whose bytes are already what the formatter would write, but for some quotes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Canonical {
    pub(super) head: Head,
    pub(super) end_kind: End,
    /// Where the statement and any comment after it end, without the line break.
    pub(super) end: usize,
    /// The body is `...` on the header's own line.
    pub(super) is_stub: bool,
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

/// How the colons of a slice are spaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slice {
    None,
    /// Nothing before the colon tells yet.
    Open,
    Tight,
    Loose,
}

#[derive(Debug, Clone, Copy)]
struct Bracket {
    place: Place,
    close: Kind,
    /// Every element is on a line of its own.
    exploded: bool,
    /// Bytes on the line that an exploded bracket starts on, up to the bracket.
    header: u32,
    has_lines: bool,
    /// Several elements share the line after the bracket.
    is_shared: bool,
    /// Its closing bracket is on a line of its own after contents without a last comma.
    is_left: bool,
    /// Bytes in the strings on the lines before this one, where the contents are nothing but
    /// strings that Python joins.
    strings: u32,
    /// The parentheses are needed only around a tuple or part of an expression.
    is_doubtful: bool,
    /// The operand being read follows a unary operator.
    after_unary: bool,
    annotated: bool,
    slice: Slice,
    /// A bound in this slice is more than one token.
    has_long_bound: bool,
    lambdas: u8,
    commas: u16,
    /// Tokens since the last comma or colon.
    tokens: u16,
    /// Whether what came before a bracket in this element lets the bracket hug or explode.
    simple: bool,
}

impl Bracket {
    const fn at(place: Place, close: Kind) -> Self {
        Self {
            place,
            close,
            exploded: false,
            header: 0,
            has_lines: false,
            is_shared: false,
            is_left: false,
            strings: 0,
            is_doubtful: false,
            after_unary: false,
            annotated: false,
            slice: Slice::None,
            has_long_bound: false,
            lambdas: 0,
            commas: 0,
            tokens: 0,
            simple: true,
        }
    }
}

/// What a check needs that is worth keeping between statements.
#[derive(Debug)]
pub(super) struct Buffers {
    outer: [Bracket; MAX_DEPTH],
    /// Where single quotes have to become double ones.
    pub(super) quotes: Vec<usize>,
}

impl Default for Buffers {
    fn default() -> Self {
        Self {
            outer: [Bracket::at(Place::Statement, Kind::End); MAX_DEPTH],
            quotes: Vec::new(),
        }
    }
}

/// Stands for whatever comes before a string that continues the one on the line above.
const LINE_START: Kind = Kind::Keyword;

struct Reader<'a> {
    source: &'a [u8],
    at: usize,
    line_start: usize,
    /// The first byte on the line after its indentation.
    first: usize,
    indent: usize,
    buffers: &'a mut Buffers,
    depth: usize,
    current: Bracket,
    head: Head,
    previous: Kind,
    previous_unary: bool,
    assign_spaced: bool,
    count: u32,
    /// An exploded bracket has just closed, so little may follow it.
    after_explosion: bool,
    /// The parentheses just closed are redundant unless an operator follows.
    needs_operator: bool,
    /// The operand being read is a number or a dotted name.
    is_simple_operand: bool,
    /// The operand being read is the right side of a `**` without spaces.
    is_exponent: bool,
    /// Bytes before this line in a bracket whose whole contents took one line of their own.
    /// They have to be too long to share a line.
    joined: Option<usize>,
    hug: bool,
}

/// Reads a statement that starts at `start`, `indent` columns into its line. Returns nothing
/// for a statement that has to change, and for any that this quick check does not cover.
pub(super) fn read(
    source: &[u8],
    start: usize,
    indent: usize,
    hug: bool,
    buffers: &mut Buffers,
) -> Option<Canonical> {
    buffers.quotes.clear();
    let mut reader = Reader {
        source,
        at: start,
        line_start: start - indent,
        first: start,
        indent,
        buffers,
        depth: 0,
        current: Bracket::at(Place::Statement, Kind::End),
        head: Head::Expression,
        previous: Kind::End,
        previous_unary: false,
        assign_spaced: false,
        count: 0,
        after_explosion: false,
        needs_operator: false,
        is_simple_operand: false,
        is_exponent: false,
        joined: None,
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
                    if self.joined.is_some() {
                        return None;
                    }
                    if self.depth == 0 {
                        return self.end(end);
                    }
                    if self.previous != Kind::Comma {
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
                    self.string(start, start)?;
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
            let starts_line = start == self.first;
            if self.space_before(kind, spaced)? != spaced && !starts_line {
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

    fn string(&mut self, start: usize, quote: usize) -> Option<()> {
        self.at = literals::string_end(self.source, start, quote)?;
        if self.source[quote] == b'\'' {
            self.buffers.quotes.extend([quote, self.at - 1]);
        }
        Some(())
    }

    fn word(&mut self, start: usize) -> Option<Kind> {
        let word = Word::at(self.source, start);
        let end = word.end;
        let length = end - start;
        if length <= 2 && CLASS[usize::from(self.byte(end))] == QUOTE {
            self.string(start, end)?;
            return Some(Kind::String);
        }
        self.at = end;
        if self.count == 0 {
            self.head = word.head();
            if matches!(self.head, Head::Match | Head::Case | Head::TypeAlias) {
                return None;
            }
        } else if self.count == 1 && self.head == Head::Async {
            self.head = word.head();
        }
        Some(word.kind())
    }

    /// Whether a token has a space before it, or nothing where the quick check gives up. It
    /// must agree with `spacing::annotate`.
    fn space_before(&mut self, kind: Kind, is_spaced: bool) -> Option<bool> {
        let previous = self.previous;
        let after_operand = previous.ends_operand();
        let is_first = self.count == 0;
        if self.needs_operator {
            if kind.ends_operand() || matches!(kind, Kind::Comma | Kind::Colon | Kind::Assign) {
                return None;
            }
            self.needs_operator = false;
        }
        if self.after_explosion
            && !(kind.closes()
                || kind == Kind::Comma
                || kind == Kind::Colon && self.depth == 0
                || kind == Kind::Arrow)
        {
            return None;
        }
        if self.previous == Kind::Colon && self.current.slice == Slice::Open && kind != Kind::Colon
        {
            self.current.slice = if is_spaced {
                Slice::Loose
            } else {
                Slice::Tight
            };
        }
        let mut unary = false;
        let spaced = match kind {
            Kind::Name if previous == Kind::Ellipsis && self.head == Head::From => false,
            Kind::Name | Kind::Number | Kind::String | Kind::Ellipsis => {
                let has_strings = self.current.strings > 0;
                if after_operand
                    || kind == Kind::String && self.is_exponent
                    || kind != Kind::String && has_strings
                {
                    return None;
                }
                if previous != Kind::Dot {
                    self.current.after_unary = self.previous_unary;
                    self.is_simple_operand = matches!(kind, Kind::Name | Kind::Number);
                }
                self.spaced_after()
            }
            Kind::Dot => {
                if previous == Kind::Number || self.byte(self.at).is_ascii_digit() {
                    return None;
                }
                self.head == Head::From && self.count == 1
            }
            Kind::Comma if self.current.strings > 0 => return None,
            Kind::Comma => {
                self.current.annotated = false;
                self.end_slice()?;
                self.current.commas = self.current.commas.saturating_add(1);
                let is_lost = self.after_explosion && !self.current.exploded;
                self.after_explosion = false;
                let is_shared = self.current.exploded && !self.ends_line();
                self.current.is_shared |= is_shared;
                if is_lost || is_shared && self.current.has_lines {
                    return None;
                }
                false
            }
            Kind::CloseParen | Kind::CloseBracket | Kind::CloseBrace => {
                self.close(kind)?;
                false
            }
            Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace => return self.open(kind),
            Kind::Colon => self.colon(is_spaced)?,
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
            Kind::DoubleStar => self.power(is_spaced)?,
            Kind::Await => {
                if self.source.get(self.at + 1) == Some(&b'(') {
                    return None;
                }
                self.spaced_after()
            }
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
            _ => self.current.tokens = self.current.tokens.saturating_add(u16::from(!unary)),
        }
        self.is_exponent &= unary
            || matches!(
                kind,
                Kind::Name | Kind::Number | Kind::Dot | Kind::DoubleStar
            );
        self.previous = kind;
        self.previous_unary = unary;
        Some(spaced)
    }

    /// Whether `**` has spaces, which it loses between two simple operands.
    fn power(&mut self, spaced: bool) -> Option<bool> {
        if self.current.after_unary || self.is_exponent || spaced == self.is_simple_operand {
            return None;
        }
        self.is_exponent = !spaced;
        Some(spaced)
    }

    fn ends_line(&self) -> bool {
        let next = self.byte(self.at);
        next == b'\n' || next == b' ' && self.byte(self.at + 1) == b' '
    }

    fn spaced_after(&self) -> bool {
        let starts_bound = self.previous == Kind::Colon && self.current.slice == Slice::Tight
            || self.previous == Kind::DoubleStar && self.is_exponent;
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

    fn colon(&mut self, is_spaced: bool) -> Option<bool> {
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
        bracket.has_long_bound |= bracket.tokens > 1;
        if bracket.tokens == 0 {
            if bracket.slice == Slice::None {
                bracket.slice = Slice::Open;
            }
            return Some(previous == Kind::Comma);
        }
        let slice = if is_spaced {
            Slice::Loose
        } else {
            Slice::Tight
        };
        if matches!(bracket.slice, Slice::None | Slice::Open) {
            bracket.slice = slice;
        }
        (bracket.slice == slice).then_some(is_spaced)
    }

    /// Checks that a slice has spaces around its colons only for a bound of several tokens.
    fn end_slice(&mut self) -> Option<()> {
        let bracket = &mut self.current;
        let has_long_bound = bracket.has_long_bound || bracket.tokens > 1;
        let slice = std::mem::replace(&mut bracket.slice, Slice::None);
        bracket.has_long_bound = false;
        let is_right = match slice {
            Slice::None | Slice::Open => true,
            Slice::Tight => !has_long_bound,
            Slice::Loose => has_long_bound,
        };
        is_right.then_some(())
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
            _ if self.head == Head::Def && is_statement && after_operand => {
                (Place::Parameters, Kind::CloseParen)
            }
            _ if after_operand => (Place::Arguments, Kind::CloseParen),
            _ => (Place::Group, Kind::CloseParen),
        };
        if self.is_exponent {
            return None;
        }
        self.is_simple_operand = false;
        if !after_operand {
            self.current.after_unary = self.previous_unary;
        }
        let mut is_doubtful = false;
        if place == Place::Group {
            let imports = self.previous == Kind::Import && self.head == Head::From;
            let explodes = self.byte(self.at) == b'\n';
            let is_redundant = is_statement || self.previous == Kind::OpenParen;
            if is_redundant && !imports {
                let is_target = self.head == Head::For && self.previous != Kind::In;
                if is_target || matches!(self.head, Head::Del | Head::With | Head::Raise) {
                    return None;
                }
                is_doubtful = !self.follows_operator();
                if self.previous == Kind::End || explodes && !is_doubtful {
                    return None;
                }
            } else if imports && !explodes {
                return None;
            }
            self.current.simple |= imports;
        }
        self.current.tokens = self.current.tokens.saturating_add(2);
        if self.depth == MAX_DEPTH {
            return None;
        }
        self.buffers.outer[self.depth] = self.current;
        self.depth += 1;
        self.current = Bracket {
            is_doubtful,
            ..Bracket::at(place, close)
        };
        self.previous = kind;
        self.previous_unary = false;
        Some(spaced)
    }

    fn close(&mut self, kind: Kind) -> Option<()> {
        self.end_slice()?;
        let closed = self.current;
        if closed.close != kind {
            return None;
        }
        let trails_comma = self.previous == Kind::Comma;
        let is_single_tuple = closed.place == Place::Group && closed.commas == 1;
        let is_right = if closed.exploded && is_single_tuple {
            false
        } else if closed.exploded {
            trails_comma && closed.has_lines || closed.is_left
        } else {
            !trails_comma || is_single_tuple
        };
        if !is_right {
            return None;
        }
        if self.head == Head::Class && self.previous == Kind::OpenParen {
            return None;
        }
        if self.after_explosion && closed.commas > 0 {
            return None;
        }
        self.needs_operator = closed.is_doubtful && closed.commas == 0 && closed.strings == 0;
        self.is_simple_operand = false;
        self.depth -= 1;
        self.current = self.buffers.outer[self.depth];
        self.after_explosion |= closed.exploded;
        self.current.simple &= self.previous == Kind::OpenParen;
        Some(())
    }

    /// Moves to the next line inside brackets. Only a bracket with one element per line, each
    /// followed by a comma, is covered.
    fn newline(&mut self, end: usize) -> Option<()> {
        if self.needs_operator || !self.line_fits(end) {
            return None;
        }
        if self.previous.opens() && !self.current.exploded {
            self.current.header = (end - self.line_start) as u32;
            self.explode()?;
        } else if !self.current.exploded {
            return None;
        } else if self.previous == Kind::Comma {
            if self.current.is_shared {
                return None;
            }
            self.current.has_lines = true;
        } else if self.joins_next_string() {
            let has_prefix = !matches!(self.byte(self.first), b'"' | b'\'');
            self.current.strings += (end - self.first - 2 - usize::from(has_prefix)) as u32;
            self.current.tokens = 0;
            self.previous = LINE_START;
        } else {
            self.leave_contents(end)?;
        }
        self.next_line(end)
    }

    /// Checks that a bracket at the end of its line may have its elements on lines of their
    /// own: everything around it on this line has to stay as it is.
    fn explode(&mut self) -> Option<()> {
        let mut inner = self.current;
        for outer in self.buffers.outer[..self.depth].iter().rev() {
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

    /// Whether this line holds one string and the next line goes on with another.
    fn joins_next_string(&self) -> bool {
        let is_string = self.previous == Kind::String && self.current.tokens == 1;
        let next = self.source[self.at + 1..].trim_ascii_start();
        is_string
            && matches!(self.current.place, Place::Arguments | Place::Group)
            && !self.current.has_lines
            && self.current.commas == 0
            && matches!(
                next,
                [b'"' | b'\'', ..] | [b'f' | b'r' | b'b', b'"' | b'\'', ..]
            )
    }

    /// Accepts contents that take one line of their own and have no comma after them.
    fn leave_contents(&mut self, end: usize) -> Option<()> {
        let bracket = self.current;
        let shares_line = match bracket.place {
            Place::Arguments => true,
            Place::Collection => bracket.commas == 0,
            Place::Group => bracket.strings > 0,
            _ => false,
        };
        let outer = self.buffers.outer[self.depth - 1];
        let stands_alone = outer.place == Place::Statement || outer.exploded;
        if !shares_line || !stands_alone || bracket.has_lines || self.after_explosion {
            return None;
        }
        if bracket.strings > 0 {
            let is_string = bracket.tokens == 1 && self.previous == Kind::String;
            if !is_string || bracket.strings as usize + end - self.line_start <= LIMIT {
                return None;
            }
        }
        self.current.is_left = true;
        self.joined = Some((bracket.header + bracket.strings) as usize + end - self.first);
        Some(())
    }

    fn line_fits(&mut self, end: usize) -> bool {
        let length = end - self.line_start;
        let had_to_break = self.joined.take().is_none_or(|before| {
            let lines = &self.source[self.line_start.saturating_sub(before + 2 * LIMIT)..end];
            before + length - self.indent > LIMIT && lines.is_ascii()
        });
        length <= LIMIT && had_to_break
    }

    fn next_line(&mut self, end: usize) -> Option<()> {
        let mut start = end + 1;
        loop {
            let rest = &self.source[start.min(self.source.len())..];
            let blanks = rest.iter().position(|&byte| byte != b' ')?;
            self.line_start = start;
            self.at = start + blanks;
            self.first = self.at;
            let byte = rest[blanks];
            if byte == b'#' {
                if blanks != self.indent || !self.takes_comment() {
                    return None;
                }
                self.current.has_lines = true;
                start = self.comment_end(self.at)? + 1;
                continue;
            }
            if matches!(byte, b')' | b']' | b'}') {
                self.indent -= INDENT;
                if self.previous != Kind::Comma && !self.current.is_left {
                    return None;
                }
            } else if self.current.is_left {
                return None;
            }
            return (blanks == self.indent && byte != b'\n').then_some(());
        }
    }

    /// Whether a comment may have the next line to itself.
    fn takes_comment(&self) -> bool {
        let outer = self.buffers.outer[self.depth - 1];
        let stands_alone = outer.place == Place::Statement || outer.exploded;
        self.previous == Kind::Comma || self.previous.opens() && stands_alone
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
        let is_definition = matches!(self.head, Head::Def | Head::Class);
        if is_definition && self.source[end..].starts_with(b" ...\n") {
            return self.finish(end + 4, End::Header, true);
        }
        if self.byte(end) == b' ' {
            if self.joined.is_some() {
                return None;
            }
            end = self.comment_after(end)?;
        } else if self.byte(end) != b'\n' {
            return None;
        }
        if is_definition {
            let rest = &self.source[end..];
            let next = rest.iter().find(|byte| !byte.is_ascii_whitespace());
            if next == Some(&b'.') {
                return None;
            }
        }
        self.finish(end, End::Header, false)
    }

    fn end(&mut self, end: usize) -> Option<Canonical> {
        if self.head.is_compound() || self.previous == Kind::Comma || self.needs_operator {
            return None;
        }
        self.finish(end, End::Newline, false)
    }

    fn finish(&mut self, end: usize, end_kind: End, is_stub: bool) -> Option<Canonical> {
        let is_string = self.count == 1 && self.previous == Kind::String;
        (self.line_fits(end) && !is_string).then_some(Canonical {
            head: self.head,
            end_kind,
            end,
            is_stub,
        })
    }

    fn follows_operator(&self) -> bool {
        matches!(
            self.previous,
            Kind::Plus
                | Kind::Minus
                | Kind::Star
                | Kind::Slash
                | Kind::DoubleSlash
                | Kind::Percent
                | Kind::Shift
                | Kind::Ampersand
                | Kind::Caret
                | Kind::Pipe
                | Kind::Compare
                | Kind::And
                | Kind::Or
                | Kind::Not
        )
    }
}
