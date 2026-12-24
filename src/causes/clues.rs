//! Reads what a type checker says is wrong, and which name it is about.

use std::path::Path;

use super::shapes::SHAPES;

/// Languages whose code can name each other's declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Language {
    Python,
    Script,
    Rust,
    Go,
}

impl Language {
    pub(super) fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "py" | "pyi" => Some(Self::Python),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "svelte" | "vue" => {
                Some(Self::Script)
            }
            "rs" => Some(Self::Rust),
            "go" => Some(Self::Go),
            _ => None,
        }
    }
}

/// What is wrong with the arguments of a call.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Problem<'a> {
    Count,
    Missing(&'a str),
    Unexpected(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Clue<'a> {
    /// A value of one type goes to a parameter of another.
    Argument {
        /// The checker may leave it to the place.
        function: Option<&'a str>,
        parameter: Option<&'a str>,
        given: &'a str,
        wanted: &'a str,
    },
    /// A call has too many arguments, or too few.
    Call {
        function: Option<&'a str>,
        problem: Problem<'a>,
    },
    /// A value has a type that can't be used like this.
    Value {
        given: &'a str,
        subject: Subject<'a>,
    },
    /// A type has no such field or method.
    Member {
        owner: &'a str,
        member: &'a str,
    },
    Module(&'a str),
    /// A name that nothing in the file declares.
    Name(&'a str),
}

/// Where the value is, next to the place that the checker prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Subject<'a> {
    Whole,
    /// The name there, whatever follows it.
    Variable,
    /// It starts there, and this member follows it.
    Before(&'a str),
    /// It starts there, and an index follows it.
    BeforeIndex,
    /// It starts there, and something follows it.
    Object,
    /// It is on the line, after an equals sign or a `return`.
    Assigned,
    /// This member of it is there, or somewhere on the line.
    Of(&'a str),
}

/// Returns the clue in a message, and which shape it has.
pub(super) fn read(language: Language, message: &str) -> Option<(usize, Clue<'_>)> {
    if message.starts_with("warning") {
        return None;
    }
    let mut shapes = SHAPES.iter().enumerate();
    shapes.find_map(|(index, (own, words, make))| {
        let parts = (*own == language).then(|| parts(message, words))??;
        Some((index, make(&parts)))
    })
}

/// Returns what is between the words, if the text has all of them in this order.
fn parts<'a>(text: &'a str, words: &[&str]) -> Option<Vec<&'a str>> {
    let (first, others) = words.split_first()?;
    let mut rest = text.split_once(first)?.1;
    let part = |word: &&str| {
        let (part, after) = if word.is_empty() {
            (rest, "")
        } else {
            rest.split_once(word)?
        };
        rest = after;
        Some(part)
    };
    others.iter().map(part).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_checker_names_the_function_its_own_way() {
        let wanted = "error[invalid-argument-type]: Argument to function `f` is incorrect: \
                      Expected `int`, found `str`";
        for (language, message, function) in [
            (Language::Python, wanted, Some("function `f`")),
            (
                Language::Python,
                "error: Argument of type \"str\" cannot be assigned to parameter \"x\" of type \
                 \"int\" in function \"f\"",
                Some("f"),
            ),
            (
                Language::Python,
                "error: Argument 1 to \"f\" of \"C\" has incompatible type \"str\"; expected \
                 \"int\"  [arg-type]",
                Some("f\" of \"C"),
            ),
            (
                Language::Script,
                "error TS2345: Argument of type 'str' is not assignable to parameter of type \
                 'int'.",
                None,
            ),
            (
                Language::Go,
                "cannot use str as int value in argument to lib.F",
                Some("lib.F"),
            ),
        ] {
            let Some((
                _,
                Clue::Argument {
                    function: name,
                    given,
                    wanted,
                    ..
                },
            )) = read(language, message)
            else {
                panic!("{message}");
            };
            assert_eq!((name, given, wanted), (function, "str", "int"));
        }
    }

    #[test]
    fn warnings_and_messages_of_other_languages_give_no_clue() {
        let message = "Cannot find name 'a'.";
        assert!(read(Language::Script, message).is_some());
        assert_eq!(read(Language::Rust, message), None);
        let message = "warning: Import \"a\" could not be resolved from source";
        assert_eq!(read(Language::Python, message), None);
    }
}
