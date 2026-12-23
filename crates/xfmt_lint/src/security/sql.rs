use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan, pieces::Piece, value::Built};

const PYTHON: &str = "This puts a value into the SQL text, so the value can change the query. Pass it separately: `execute(\"... WHERE id = %s\", (id,))`, or `?` for SQLite.";
const NODE: &str = "This puts a value into the SQL text, so the value can change the query. Pass it separately: `query(\"... WHERE id = $1\", [id])`, or `?` for MySQL and SQLite.";
const RUST: &str = "This puts a value into the SQL text, so the value can change the query. Pass it separately: `query(\"... WHERE id = $1\").bind(id)`.";

/// Words in a variable's name that say it holds a piece of SQL instead of a value.
const NAMES_SQL: &[&str] = &[
    "clause",
    "expr",
    "sql",
    "column",
    "col",
    "table",
    "placeholder",
    "param",
    "query",
    "where",
    "ident",
    "select",
    "alias",
    "bind",
    "mark",
    "cond",
    "filter",
    "field",
    "schema",
    "order",
    "slot",
    "excluded",
    "ph",
];

impl Scan<'_> {
    pub(super) fn check_sql(&mut self, index: usize, code: Code) {
        let is_query = matches!(
            code,
            word::EXECUTE
                | word::EXECUTEMANY
                | word::EXECUTESCRIPT
                | word::QUERY
                | word::QUERY_AS
                | word::QUERY_RAW
                | word::EXECUTE_RAW
                | word::RAW
                | word::UNSAFE
                | word::PREPARE
                | word::EXEC
                | word::RUN
                | word::QUERY_RAW_UNSAFE
                | word::EXECUTE_RAW_UNSAFE
                | word::EXEC_DRIVER_SQL
                | word::READ_SQL
                | word::READ_SQL_QUERY
        );
        if !is_query || self.language == Language::C {
            return;
        }
        let Some(mut query) = self.first_argument(index + 1) else {
            return;
        };
        let at = query.start;
        let wrapper = (at..query.end.min(at + 4)).find(|&at| self.code(at).is(b'('));
        if let Some(open) = wrapper
            && self.text(open - 1) == b"text"
            && self.close_of(open) == Some(query.end - 1)
            && let Some(inner) = self.first_argument(open)
        {
            query = inner;
        }
        let splices = self
            .built_text(query)
            .is_some_and(|text| self.splices_a_value(&text));
        if splices {
            let message = match self.language {
                Language::Python => PYTHON,
                Language::TypeScript => NODE,
                _ => RUST,
            };
            self.report(Rule::SqlInjection, at, message);
        }
    }

    fn splices_a_value(&self, built: &Built) -> bool {
        let pieces = &built.pieces;
        let text: Vec<_> = pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Text(text) => Some(&self.source[text.clone()]),
                Piece::Value(_) => None,
            })
            .collect();
        if matches!(pieces.first(), Some(Piece::Value(_))) || !is_query(&text.join(&b'\n')) {
            return false;
        }
        let mut quotes = 0;
        for (index, piece) in pieces.iter().enumerate() {
            let Piece::Text(text) = piece else {
                continue;
            };
            let text = &self.source[text.clone()];
            quotes += text.iter().filter(|&&byte| byte == b'\'').count();
            let Some(Piece::Value(value)) = pieces.get(index + 1) else {
                continue;
            };
            let next = match pieces.get(index + 2) {
                Some(Piece::Text(next)) => self.source[next.clone()].first().copied(),
                _ => None,
            };
            let is_part_of_name = next.is_some_and(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'(')
            });
            let is_value = quotes % 2 == 1 || (follows_comparison(text) && !is_part_of_name);
            if is_value
                && !names_sql(&self.source[value.clone()])
                && self.is_open(value, built.origin)
            {
                return true;
            }
        }
        false
    }
}

pub(crate) fn is_query(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text).to_ascii_lowercase();
    let start = text.trim_start_matches(|letter: char| !letter.is_ascii_alphabetic());
    let mut words = start.split_ascii_whitespace();
    match words.next().unwrap_or_default() {
        "select" => text.contains("from") || text.contains("where"),
        "insert" | "replace" => words.next() == Some("into"),
        "delete" => words.next() == Some("from"),
        "update" => words.any(|word| word == "set"),
        "with" => words.any(|word| word == "as"),
        _ => false,
    }
}

pub(crate) fn follows_comparison(text: &[u8]) -> bool {
    let text = text.trim_ascii_end();
    let ends_with_like = text.len() > 5 && text[text.len() - 5..].eq_ignore_ascii_case(b" like");
    ends_with_like || text.last().is_some_and(|byte| b"=<>".contains(byte))
}

pub(crate) fn names_sql(value: &[u8]) -> bool {
    let value = String::from_utf8_lossy(value);
    let words = value.split(|letter: char| !letter.is_ascii_alphanumeric());
    let mut has_name = false;
    for word in words {
        let word = word.to_ascii_lowercase();
        has_name |= NAMES_SQL
            .iter()
            .any(|name| word == *name || (name.len() > 3 && word.contains(name)));
    }
    has_name
}
