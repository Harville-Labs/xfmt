//! The conditions in `//go:build` and `// +build` lines.

use std::fmt;

const MAX_SIZE: usize = 1000;
const MAX_DEPTH: usize = 100;
/// The most operators in a `// +build` line that gofmt still translates.
const MAX_OLD_SIZE: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Condition {
    Tag(String),
    Not(Box<Self>),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
}

use Condition::{And, Not, Or, Tag};

impl fmt::Display for Condition {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let mut join = |left: &Self, operator, right: &Self, is_other: fn(&Self) -> bool| {
            for (index, side) in [left, right].into_iter().enumerate() {
                if index > 0 {
                    formatter.write_str(operator)?;
                }
                if is_other(side) {
                    write!(formatter, "({side})")?;
                } else {
                    write!(formatter, "{side}")?;
                }
            }
            Ok(())
        };
        match self {
            And(left, right) => join(left, " && ", right, |side| matches!(side, Or(..))),
            Or(left, right) => join(left, " || ", right, |side| matches!(side, And(..))),
            Tag(tag) => formatter.write_str(tag),
            Not(inner) if matches!(**inner, And(..) | Or(..)) => write!(formatter, "!({inner})"),
            Not(inner) => write!(formatter, "!{inner}"),
        }
    }
}

/// Returns the condition behind `//go:build`.
pub(super) fn new_style(line: &str) -> Option<&str> {
    condition_of(line.trim_end().strip_prefix("//go:build")?)
}

/// Returns the condition behind `// +build`.
pub(super) fn old_style(line: &str) -> Option<&str> {
    condition_of(line.strip_prefix("//")?.trim().strip_prefix("+build")?)
}

fn condition_of(rest: &str) -> Option<&str> {
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// Works out the condition of a file from all its lines of both kinds. Returns `None` if they
/// aren't valid.
pub(super) fn combine<'a>(
    mut new: impl Iterator<Item = &'a str>,
    old: impl Iterator<Item = &'a str>,
) -> Option<Condition> {
    if let Some(line) = new.next() {
        return match new.next() {
            None => Parser::parse(new_style(line)?),
            Some(_) => None,
        };
    }
    let mut all = None;
    for line in old {
        let next = parse_old(old_style(line)?)?;
        all = Some(match all {
            None => next,
            Some(all) => And(Box::new(all), Box::new(next)),
        });
    }
    all
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Tag(&'a str),
    Not,
    And,
    Or,
    Open,
    Close,
    End,
}

struct Parser<'a> {
    rest: &'a str,
    token: Token<'a>,
    size: usize,
    depth: usize,
}

fn is_part(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '.')
}

impl<'a> Parser<'a> {
    fn parse(text: &'a str) -> Option<Condition> {
        let mut parser = Self {
            rest: text,
            token: Token::End,
            size: 0,
            depth: 0,
        };
        parser.next()?;
        let condition = parser.or()?;
        (parser.token == Token::End).then_some(condition)
    }

    fn next(&mut self) -> Option<()> {
        let rest = self.rest.trim_start_matches([' ', '\t']);
        let (token, length) = match rest.as_bytes() {
            [] => (Token::End, 0),
            [b'(', ..] => (Token::Open, 1),
            [b')', ..] => (Token::Close, 1),
            [b'!', ..] => (Token::Not, 1),
            [b'&', b'&', ..] => (Token::And, 2),
            [b'|', b'|', ..] => (Token::Or, 2),
            _ => {
                let length = rest.len() - rest.trim_start_matches(is_part).len();
                if length == 0 {
                    return None;
                }
                (Token::Tag(&rest[..length]), length)
            }
        };
        self.token = token;
        self.rest = &rest[length..];
        Some(())
    }

    fn or(&mut self) -> Option<Condition> {
        let mut left = self.and()?;
        while self.token == Token::Or {
            self.next()?;
            left = Or(Box::new(left), Box::new(self.and()?));
        }
        Some(left)
    }

    fn and(&mut self) -> Option<Condition> {
        let mut left = self.not()?;
        while self.token == Token::And {
            self.next()?;
            left = And(Box::new(left), Box::new(self.not()?));
        }
        Some(left)
    }

    fn not(&mut self) -> Option<Condition> {
        self.size += 1;
        if self.size > MAX_SIZE {
            return None;
        }
        if self.token != Token::Not {
            return self.atom();
        }
        self.next()?;
        Some(Not(Box::new(self.atom()?)))
    }

    fn atom(&mut self) -> Option<Condition> {
        match self.token {
            Token::Tag(tag) => {
                self.next()?;
                Some(Tag(tag.to_owned()))
            }
            Token::Open if self.depth < MAX_DEPTH => {
                self.depth += 1;
                self.next()?;
                let inner = self.or()?;
                if self.token != Token::Close {
                    return None;
                }
                self.next()?;
                self.depth -= 1;
                Some(inner)
            }
            _ => None,
        }
    }
}

fn parse_old(text: &str) -> Option<Condition> {
    let mut size = 0;
    let mut all: Option<Condition> = None;
    for clause in text.split_whitespace() {
        let mut joined: Option<Condition> = None;
        for word in clause.split(',') {
            let condition = parse_old_word(word);
            joined = Some(match joined {
                None => condition,
                Some(joined) => {
                    size += 1;
                    And(Box::new(joined), Box::new(condition))
                }
            });
        }
        all = match (all, joined) {
            (Some(all), Some(joined)) => {
                size += 1;
                Some(Or(Box::new(all), Box::new(joined)))
            }
            (all, joined) => all.or(joined),
        };
        if size > MAX_OLD_SIZE {
            return None;
        }
    }
    Some(all.unwrap_or_else(|| Tag("ignore".to_owned())))
}

fn parse_old_word(word: &str) -> Condition {
    let ignored = || Tag("ignore".to_owned());
    if word == "!" || word.starts_with("!!") {
        return ignored();
    }
    let tag = word.strip_prefix('!').unwrap_or(word);
    let condition = if !tag.is_empty() && tag.chars().all(is_part) {
        Tag(tag.to_owned())
    } else {
        ignored()
    };
    if tag.len() < word.len() {
        Not(Box::new(condition))
    } else {
        condition
    }
}

impl Condition {
    /// Moves each `!` down to the tags.
    fn push_not(&self, is_negated: bool) -> Self {
        match self {
            Tag(_) if is_negated => Not(Box::new(self.clone())),
            Tag(_) => self.clone(),
            Not(inner) => inner.push_not(!is_negated),
            And(left, right) | Or(left, right) => {
                let left = Box::new(left.push_not(is_negated));
                let right = Box::new(right.push_not(is_negated));
                if matches!(self, And(..)) == is_negated {
                    Or(left, right)
                } else {
                    And(left, right)
                }
            }
        }
    }

    fn split_and<'a>(&'a self, out: &mut Vec<&'a Self>) {
        match self {
            And(left, right) => {
                left.split_and(out);
                right.split_and(out);
            }
            _ => out.push(self),
        }
    }

    fn split_or<'a>(&'a self, out: &mut Vec<&'a Self>) {
        match self {
            Or(left, right) => {
                left.split_or(out);
                right.split_or(out);
            }
            _ => out.push(self),
        }
    }

    /// Returns the `// +build` lines that mean the same, or `None` if this is too complex.
    pub(super) fn old_lines(&self) -> Option<Vec<String>> {
        let condition = self.push_not(false);
        let mut lines = Vec::new();
        let mut ands = Vec::new();
        condition.split_and(&mut ands);
        for and in ands {
            let mut ors = Vec::new();
            and.split_or(&mut ors);
            let mut words = Vec::new();
            for or in ors {
                let mut literals = Vec::new();
                or.split_and(&mut literals);
                if literals.iter().any(|literal| matches!(literal, Or(..))) {
                    return None;
                }
                let literals: Vec<String> = literals.iter().map(ToString::to_string).collect();
                words.push(literals.join(","));
            }
            lines.push(words);
        }
        if lines.iter().all(|words| words.len() == 1) {
            return Some(vec![format!("// +build {}", lines.concat().join(","))]);
        }
        let lines = lines.iter();
        Some(
            lines
                .map(|words| format!("// +build {}", words.join(" ")))
                .collect(),
        )
    }
}
