//! How each type checker words the errors that can share a cause.

use super::{
    clues::{Clue, Language, Problem, Subject},
    source::is_word,
};

type Make = for<'a> fn(&[&'a str]) -> Clue<'a>;

/// The words around the parts that differ, and what those parts are.
pub(super) const SHAPES: &[(Language, &[&str], Make)] = &[
    (
        Language::Python,
        &[
            "error[invalid-argument-type]",
            "Argument to ",
            " is incorrect: Expected `",
            "`, found `",
            "`",
        ],
        |parts| argument(Some(parts[1]), None, parts[3], parts[2]),
    ),
    (
        Language::Python,
        &[
            "error: Argument of type \"",
            "\" cannot be assigned to parameter \"",
            "\" of type \"",
            "\" in function \"",
            "\"",
        ],
        |parts| argument(Some(parts[3]), Some(parts[1]), parts[0], parts[2]),
    ),
    (
        Language::Python,
        &[
            "error: Argument ",
            " to \"",
            "\" has incompatible type \"",
            "\"; expected \"",
            "\"  [",
        ],
        |parts| argument(Some(parts[1]), None, parts[2], parts[3]),
    ),
    (
        Language::Script,
        &[
            "Argument of type '",
            "' is not assignable to parameter of type '",
            "'.",
        ],
        |parts| argument(None, None, parts[0], parts[1]),
    ),
    (
        Language::Go,
        &["cannot use ", " as ", " value in argument to ", ""],
        |parts| argument(Some(parts[2]), None, parts[0], parts[1]),
    ),
    (
        Language::Python,
        &["error: Argument missing for parameter \"", "\""],
        |parts| call(None, Problem::Missing(parts[0])),
    ),
    (
        Language::Python,
        &[
            "error: Missing positional argument \"",
            "\" in call to \"",
            "\"",
        ],
        |parts| call(Some(parts[1]), Problem::Missing(parts[0])),
    ),
    (
        Language::Python,
        &["error: Unexpected keyword argument \"", "\" for \"", "\""],
        |parts| call(Some(parts[1]), Problem::Unexpected(parts[0])),
    ),
    (
        Language::Python,
        &["error: Too many arguments for \"", "\""],
        |parts| call(Some(parts[0]), Problem::Count),
    ),
    (
        Language::Script,
        &["Expected ", " arguments, but got ", "."],
        |_| call(None, Problem::Count),
    ),
    (
        Language::Go,
        &["not enough arguments in call to ", ""],
        |parts| call(Some(parts[0]), Problem::Count),
    ),
    (
        Language::Go,
        &["too many arguments in call to ", ""],
        |parts| call(Some(parts[0]), Problem::Count),
    ),
    (
        Language::Python,
        &[
            "]: Attribute `",
            "` is not defined on `None` in union `",
            "`",
        ],
        |parts| value(parts[1], Subject::Before(parts[0])),
    ),
    (
        Language::Python,
        &["error[not-iterable]", "Object of type `", "`"],
        |parts| value(parts[1], Subject::Whole),
    ),
    (
        Language::Python,
        &[
            "error[not-subscriptable]",
            "Cannot subscript object of type `",
            "`",
        ],
        |parts| value(parts[1], Subject::BeforeIndex),
    ),
    (
        Language::Python,
        &["error: \"", "\" is not a known attribute of \"None\""],
        |parts| value("None", Subject::Of(parts[0])),
    ),
    (
        Language::Python,
        &["error: Object of type \"None\" is not subscriptable", ""],
        |_| value("None", Subject::BeforeIndex),
    ),
    (
        Language::Python,
        &[
            "error: Object of type \"None\" cannot be used as iterable",
            "",
        ],
        |_| value("None", Subject::Whole),
    ),
    (
        Language::Python,
        &["error: Operator \"", "\" not supported for \"None\""],
        |_| value("None", Subject::Whole),
    ),
    (
        Language::Python,
        &[
            "error[invalid-assignment]",
            "Object of type `",
            "` is not assignable to `",
        ],
        |parts| value(parts[1], Subject::Whole),
    ),
    (
        Language::Python,
        &[
            "error[invalid-explicit-return]",
            "expected `",
            "`, found `",
            "`",
        ],
        |parts| value(parts[2], Subject::Whole),
    ),
    (
        Language::Python,
        &["error: Type \"", "\" is not assignable to declared type \""],
        |parts| value(parts[0], Subject::Whole),
    ),
    (
        Language::Python,
        &["error: Type \"", "\" is not assignable to return type \""],
        |parts| value(parts[0], Subject::Whole),
    ),
    (
        Language::Python,
        &["(expression has type \"", "\", variable has type \""],
        |parts| value(parts[0], Subject::Assigned),
    ),
    (
        Language::Python,
        &[
            "error: Incompatible return value type (got \"",
            "\", expected \"",
        ],
        |parts| value(parts[0], Subject::Assigned),
    ),
    (
        Language::Script,
        &["Type '", "' is not assignable to type '", "'."],
        |parts| value(parts[0], Subject::Assigned),
    ),
    (
        Language::Python,
        &["error: Item \"None\" of \"", "\" has no attribute \"", "\""],
        |parts| value(parts[0], Subject::Of(parts[1])),
    ),
    (Language::Script, &["'", "' is possibly '", "'"], |parts| {
        let is_plain = parts[0].chars().all(is_word);
        value(
            parts[1],
            if is_plain {
                Subject::Variable
            } else {
                Subject::Whole
            },
        )
    }),
    (Language::Script, &["Object is possibly '", "'"], |parts| {
        value(parts[0], Subject::Object)
    }),
    (
        Language::Rust,
        &["]: no field `", "` on type `Option<", "`"],
        |parts| value("Option", Subject::Of(parts[0])),
    ),
    (
        Language::Rust,
        &["]: no method named `", "` found for enum `Option<", "`"],
        |parts| value("Option", Subject::Of(parts[0])),
    ),
    (
        Language::Python,
        &[
            "error[missing-attribute]",
            "Object of type `",
            "` has no attribute `",
            "`",
        ],
        |parts| member(parts[1], parts[2]),
    ),
    (
        Language::Python,
        &["error: Cannot access attribute \"", "\" for class \"", "\""],
        |parts| member(parts[1], parts[0]),
    ),
    (
        Language::Python,
        &["error: \"", "\" has no attribute \"", "\""],
        |parts| member(parts[0], parts[1]),
    ),
    (
        Language::Script,
        &["Property '", "' does not exist on type '", "'."],
        |parts| member(parts[1], parts[0]),
    ),
    (
        Language::Rust,
        &["]: no field `", "` on type `", "`"],
        |parts| member(parts[1], parts[0]),
    ),
    (
        Language::Rust,
        &["]: no method named `", "` found for ", " `", "`"],
        |parts| member(parts[2], parts[0]),
    ),
    (
        Language::Go,
        &[" undefined (type ", " has no field or method ", ")"],
        |parts| member(parts[0], parts[1]),
    ),
    (
        Language::Python,
        &["Cannot resolve imported module `", "`"],
        |parts| Clue::Module(parts[0]),
    ),
    (
        Language::Python,
        &["error: Import \"", "\" could not be resolved"],
        |parts| Clue::Module(parts[0]),
    ),
    (
        Language::Python,
        &["library stub for module named \"", "\""],
        |parts| Clue::Module(parts[0]),
    ),
    (
        Language::Python,
        &["error: Library stubs not installed for \"", "\""],
        |parts| Clue::Module(parts[0]),
    ),
    (Language::Script, &["Cannot find module '", "'"], |parts| {
        Clue::Module(parts[0])
    }),
    (
        Language::Script,
        &["Cannot find name '", "'. Do you need to "],
        |parts| Clue::Module(parts[0]),
    ),
    (
        Language::Go,
        &["no required module provides package ", ";"],
        |parts| Clue::Module(parts[0]),
    ),
    (
        Language::Python,
        &[
            "error[unresolved-reference]",
            "Name `",
            "` used when not defined",
        ],
        |parts| Clue::Name(parts[1]),
    ),
    (
        Language::Python,
        &["error: \"", "\" is not defined"],
        |parts| Clue::Name(parts[0]),
    ),
    (
        Language::Python,
        &["error: Name \"", "\" is not defined"],
        |parts| Clue::Name(parts[0]),
    ),
    (Language::Script, &["Cannot find name '", "'."], |parts| {
        Clue::Name(parts[0])
    }),
    (
        Language::Rust,
        &["]: cannot find ", " `", "` in this scope"],
        |parts| Clue::Name(parts[1]),
    ),
    (Language::Go, &["undefined: ", ""], |parts| {
        Clue::Name(parts[0])
    }),
];

fn argument<'a>(
    function: Option<&'a str>,
    parameter: Option<&'a str>,
    given: &'a str,
    wanted: &'a str,
) -> Clue<'a> {
    Clue::Argument {
        function,
        parameter,
        given,
        wanted,
    }
}

fn call<'a>(function: Option<&'a str>, problem: Problem<'a>) -> Clue<'a> {
    Clue::Call { function, problem }
}

fn value<'a>(given: &'a str, subject: Subject<'a>) -> Clue<'a> {
    Clue::Value { given, subject }
}

fn member<'a>(owner: &'a str, member: &'a str) -> Clue<'a> {
    Clue::Member { owner, member }
}
