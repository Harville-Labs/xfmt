//! Reads the code around an error: which call it is in, and which function a value comes from.

use xfmt_lint::Spot;

use super::clues::Subject;

/// How far to look for the other end of a bracket or for where a variable is set.
const REACH: usize = 4000;
const LINES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step<'a> {
    Name(&'a str),
    Call,
    Index,
}

pub(super) fn offset(source: &str, spot: Spot) -> Option<usize> {
    let line = usize::try_from(spot.line).ok()?.checked_sub(1)?;
    let column = usize::try_from(spot.column).ok()?.checked_sub(1)?;
    let start = match line.checked_sub(1) {
        Some(before) => source.match_indices('\n').nth(before)?.0 + 1,
        None => 0,
    };
    let text = source[start..].lines().next().unwrap_or_default();
    let mut places = text.char_indices().map(|(at, _)| at);
    Some(start + places.nth(column).unwrap_or(text.len()))
}

pub(super) fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '$')
}

pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|letter| !is_word(letter));
    words.filter(|word| !word.is_empty())
}

/// Returns the names in an expression, without numbers and what is in quotes.
pub(super) fn names(text: &str) -> impl Iterator<Item = &str> {
    let code = text.split(['"', '\'', '`']).step_by(2);
    let names = code.flat_map(words);
    names.filter(|word| !word.starts_with(|letter: char| letter.is_ascii_digit()))
}

fn word_at(text: &str) -> &str {
    let end = text.find(|letter| !is_word(letter)).unwrap_or(text.len());
    &text[..end]
}

fn word_before(text: &str) -> &str {
    let start = text.rfind(|letter| !is_word(letter));
    let start = start.map_or(0, |at| {
        at + text[at..].chars().next().map_or(1, char::len_utf8)
    });
    &text[start..]
}

/// Returns what follows the bracket that closes the one at the start.
pub(super) fn after_brackets(text: &str) -> Option<&str> {
    let mut depth = 0_usize;
    let mut letters = text.char_indices().take(REACH);
    while let Some((at, letter)) = letters.next() {
        match letter {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&text[at + 1..]);
                }
            }
            '"' | '\'' | '`' => {
                let line = text[at + 1..].lines().next().unwrap_or_default();
                if let Some(end) = line.find(letter) {
                    let end = at + 1 + end;
                    letters.by_ref().find(|(at, _)| *at == end);
                }
            }
            _ => {}
        }
    }
    None
}

/// Returns where the bracket opens that surrounds the end of the text.
fn open_bracket(text: &str) -> Option<usize> {
    let mut depth = 0_usize;
    let mut letters = text.char_indices().rev().take(REACH);
    letters.find_map(|(at, letter)| {
        match letter {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth == 0 => return Some(at),
            '(' | '[' | '{' => depth -= 1,
            _ => {}
        }
        None
    })
}

/// Reads an expression such as `a.b(c)[d].e`, and returns what follows it.
fn chain(text: &str) -> (Vec<Step<'_>>, &str) {
    let mut steps = Vec::new();
    let mut rest = text;
    loop {
        let name = word_at(rest);
        if name.is_empty() {
            break;
        }
        steps.push(Step::Name(name));
        rest = &rest[name.len()..];
        while let Some(after) = rest
            .starts_with(['(', '['])
            .then(|| after_brackets(rest))
            .flatten()
        {
            let is_call = rest.starts_with('(');
            steps.push(if is_call { Step::Call } else { Step::Index });
            rest = after;
        }
        let next = rest.trim_start();
        let dots = ["?.", "!.", ".", "::"];
        let Some(next) = dots.iter().find_map(|dot| next.strip_prefix(dot)) else {
            break;
        };
        rest = next;
    }
    (steps, rest)
}

/// Returns where the expression before `end` starts.
fn start_of(text: &str, end: usize) -> Option<usize> {
    let mut start = end;
    loop {
        let before = &text[..start];
        start = if before.ends_with([')', ']']) {
            open_bracket(&before[..start - 1])?
        } else {
            let start = start - word_before(before).len();
            let before = &text[..start];
            let dots = ["?.", "!.", ".", "::"];
            match dots.iter().find_map(|dot| before.strip_suffix(dot)) {
                Some(before) => before.len(),
                None => return Some(start),
            }
        };
    }
}

/// Returns the function that made a value, if the value is its result or a variable that was last
/// set to it.
pub(super) fn maker<'a>(source: &'a str, at: usize, subject: Subject<'_>) -> Option<&'a str> {
    let mut start = at;
    let mut end = source.len();
    if let Subject::Of(member) = subject {
        let line_start = source[..at].rfind('\n').map_or(0, |at| at + 1);
        let line = source[line_start..].lines().next()?;
        let is_there = source[at..].starts_with(member) && source[..at].ends_with('.');
        end = if is_there {
            at - 1
        } else {
            let mut places = line
                .match_indices(member)
                .filter(|(at, _)| line[..*at].ends_with('.') && word_at(&line[*at..]) == member);
            let (place, _) = places.next()?;
            if places.next().is_some() {
                return None;
            }
            line_start + place - 1
        };
        if source[..end].ends_with('?') {
            end -= 1;
        }
        start = start_of(source, end)?;
    }
    if subject == Subject::Assigned {
        start = value_on_line(source, at)?;
    }
    let text = source[start..end].trim_start_matches("await ");
    let text = text.trim_start_matches(['&', '*']);
    let argument = text[word_at(text).len()..].trim_start();
    let text = match argument.strip_prefix('=') {
        Some(value) if !value.starts_with('=') => value.trim_start(),
        _ => text,
    };
    let (mut steps, rest) = chain(text);
    let is_followed = match subject {
        Subject::Whole | Subject::Assigned => rest.starts_with(['?', '!', '"', '\'']),
        Subject::Of(_) => !rest.is_empty(),
        Subject::Variable => {
            steps.truncate(1);
            false
        }
        Subject::Before(member) => {
            let mut names = steps.iter().skip(1);
            let place = names.position(|step| *step == Step::Name(member))?;
            steps.truncate(place + 1);
            false
        }
        Subject::BeforeIndex => {
            let place = steps.iter().position(|step| *step == Step::Index)?;
            steps.truncate(place);
            false
        }
        Subject::Object => {
            let place = steps.iter().position(|step| *step == Step::Call)?;
            steps.truncate(place + 1);
            false
        }
    };
    if is_followed {
        return None;
    }
    match steps.as_slice() {
        [Step::Name(name)] => set_by(source, start, name),
        steps => called(steps),
    }
}

/// Whether a line may give a name of its own to what a loop or a function without a name gets.
fn binds(line: &str) -> bool {
    line.contains("=>") || words(line).any(|word| matches!(word, "for" | "lambda"))
}

/// Returns where the value starts that a line sets or returns.
fn value_on_line(source: &str, at: usize) -> Option<usize> {
    let start = source[..at].rfind('\n').map_or(0, |at| at + 1);
    let line = source[start..].lines().next()?;
    let mark = ["return ", " = "].into_iter().find_map(|mark| {
        let is_first = mark == " = " || line.trim_start().starts_with(mark);
        line.find(mark)
            .filter(|_| is_first)
            .map(|at| at + mark.len())
    });
    Some(start + mark?)
}

fn called<'a>(steps: &[Step<'a>]) -> Option<&'a str> {
    match steps {
        [.., Step::Name(name), Step::Call] => Some(name),
        _ => None,
    }
}

/// Goes up from a use of a variable to where it was last set, and returns the function whose result
/// it got there.
fn set_by<'a>(source: &'a str, at: usize, name: &str) -> Option<&'a str> {
    let mut end = source[..at].rfind('\n')?;
    let line = &source[end + 1..at];
    if words(line).any(|word| word == name) && binds(line) {
        return None;
    }
    for _ in 0..LINES {
        let start = source[..end].rfind('\n').map_or(0, |at| at + 1);
        let line = &source[start..end];
        if words(line).any(|word| matches!(word, "def" | "fn" | "func" | "function")) {
            return None;
        }
        let mut places = line.match_indices(name).filter(|(at, _)| {
            word_at(&line[*at..]) == name && word_before(&line[..*at]).is_empty()
        });
        let set = places.find_map(|(at, _)| {
            let (before, after) = (line[..at].trim(), line[at + name.len()..].trim_start());
            let is_plain =
                words(before).all(|word| matches!(word, "let" | "const" | "var" | "mut"));
            let value = after.split_once('=').filter(|(kind, value)| {
                let kind = kind.trim();
                let has_type = kind.starts_with(':') && !kind.contains(['(', ')', '"']);
                !value.starts_with(['=', '>']) && (kind.is_empty() || has_type)
            });
            let is_shared = after.starts_with([',', '}', ')', ']']) || before.ends_with(',');
            let is_other =
                binds(line) || before.ends_with(" as") || is_shared && after.contains(" = ");
            match value {
                Some((_, value)) if is_plain && !before.ends_with(['.', '(']) => {
                    Some(Some(start + line.len() - value.len()))
                }
                Some(_) => Some(None),
                None => is_other.then_some(None),
            }
        });
        if let Some(value) = set {
            let text = source[value?..].trim_start();
            let (steps, rest) = chain(text.trim_start_matches("await "));
            let rest = rest.lines().next().unwrap_or_default().trim_start();
            let is_whole =
                rest.is_empty() || rest.starts_with([';', '#']) || rest.starts_with("//");
            return is_whole.then(|| called(&steps)).flatten();
        }
        end = start.checked_sub(1)?;
    }
    None
}

/// Returns the function whose call has its argument, or its own name, at a place.
pub(super) fn callee(source: &str, at: usize) -> Option<&str> {
    let (steps, _) = chain(&source[at..]);
    if let [Step::Name(name), Step::Call, ..] = steps.as_slice() {
        return Some(name);
    }
    enclosing(source, at)
}

pub(super) fn enclosing(source: &str, at: usize) -> Option<&str> {
    let open = open_bracket(&source[..at])?;
    let before = source[open..].starts_with('(').then_some(&source[..open])?;
    Some(word_before(before)).filter(|name| !name.is_empty())
}

/// Returns the argument that starts at a place.
pub(super) fn argument(source: &str, at: usize) -> &str {
    let mut rest = &source[at..];
    while let Some(place) = rest.find([',', ')', ']', '}', '(', '[', '{', '\n']) {
        rest = &rest[place..];
        match rest
            .starts_with(['(', '[', '{'])
            .then(|| after_brackets(rest))
        {
            Some(Some(after)) => rest = after,
            _ => return source[at..source.len() - rest.len()].trim(),
        }
    }
    source[at..].trim()
}

/// Returns where an argument starts, counted from 1, for checkers that only say which line the call
/// is on.
pub(super) fn argument_of(source: &str, line: usize, name: &str, number: usize) -> Option<usize> {
    let text = source[line..].lines().next()?;
    let mut calls = text.match_indices(name).filter(|(at, _)| {
        text[at + name.len()..].starts_with('(') && word_before(&text[..*at]).is_empty()
    });
    let mut at = line + calls.next()?.0 + name.len();
    if calls.next().is_some() {
        return None;
    }
    let mut start = None;
    for _ in 0..number {
        at += source[at..].starts_with(['(', ',']).then_some(1)?;
        at += source[at..].len() - source[at..].trim_start().len();
        start = Some(at);
        at += argument(source, at).len();
        at += source[at..].len() - source[at..].trim_start().len();
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made_by<'a>(source: &'a str, mark: &str, subject: Subject<'_>) -> Option<&'a str> {
        maker(source, source.rfind(mark).unwrap(), subject)
    }

    #[test]
    fn a_value_comes_from_the_call_that_returned_it() {
        let source = "total = 1\nrow = db.read_row(key(1), ')')  # one\nprint(row.name)\n";
        assert_eq!(made_by(source, "row.", Subject::Whole), None);
        assert_eq!(
            made_by(source, "row.", Subject::Before("name")),
            Some("read_row")
        );
        assert_eq!(
            made_by(source, "name", Subject::Of("name")),
            Some("read_row")
        );
        assert_eq!(
            made_by(source, "print", Subject::Of("name")),
            Some("read_row")
        );
        let source = "log(readRow('b').name, readRow('c')?.size)";
        assert_eq!(
            made_by(source, "readRow('b')", Subject::Object),
            Some("readRow")
        );
        assert_eq!(
            made_by(source, "size", Subject::Of("size")),
            Some("readRow")
        );
        assert_eq!(
            made_by("f(parse(x)[1])", "parse", Subject::BeforeIndex),
            Some("parse")
        );
        assert_eq!(
            made_by("f(style=get(x))", "style", Subject::Whole),
            Some("get")
        );
    }

    #[test]
    fn a_value_that_was_set_some_other_way_has_no_maker() {
        for source in [
            "row = read()\nrow = other\nuse(row)",
            "row = read()\nfor row in rows:\n    use(row)",
            "row = read()\nrow, rest = split()\nuse(row)",
            "row = read() or 1\nuse(row)",
            "row = read()\ndef f(row):\n    use(row)",
            "row.a = read()\nuse(row)",
            "row = read().first\nuse(row)",
            "f(row=read())\nuse(row)",
        ] {
            assert_eq!(made_by(source, "row", Subject::Whole), None, "{source}");
        }
        let source = "const row: Row = await read(1);\nuse(row)";
        assert_eq!(made_by(source, "row", Subject::Whole), Some("read"));
    }

    #[test]
    fn a_value_that_a_line_sets_or_returns_can_have_a_maker() {
        for source in ["  return row(1)", "a: B = row(1)", "a.b = await row(1)"] {
            assert_eq!(made_by(source, "r", Subject::Assigned), Some("row"));
        }
        assert_eq!(made_by("row(1)", "r", Subject::Assigned), None);
    }

    #[test]
    fn an_argument_belongs_to_the_call_around_it() {
        let source = "store.put(a(1), [2], x + b(3), 4)";
        assert_eq!(callee(source, source.find('x').unwrap()), Some("put"));
        assert_eq!(callee(source, source.find("put").unwrap()), Some("put"));
        assert_eq!(callee(source, source.find('2').unwrap()), None);
        assert_eq!(argument(source, source.find('x').unwrap()), "x + b(3)");
        let third = argument_of(source, 0, "put", 3);
        assert_eq!(third, source.find('x'));
        assert_eq!(argument_of(source, 0, "put", 5), None);
        assert_eq!(argument_of(source, 0, "store", 1), None);
        assert_eq!(names("a.b('c d', 12)").collect::<Vec<_>>(), ["a", "b"]);
    }
}
