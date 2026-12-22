use std::path::Path;

use xfmt_syntax::Syntax;

use crate::{
    Finding, Rule,
    place::Place,
    token::{Token, TokenKind},
};

const STRING: &str = "";

struct Ban {
    languages: &'static [&'static str],
    tokens: &'static [&'static str],
    rule: Rule,
    message: &'static str,
}

const PYTHON: &[&str] = &["Python"];
const RUST: &[&str] = &["Rust"];
const TYPESCRIPT: &[&str] = &["TypeScript"];
const GO: &[&str] = &["Go"];

const DEBUG: &str = "Delete this debugging leftover, or use the project's logger.";
const PLACEHOLDER: &str = "Implement this now, or delete the code path that reaches it.";
const SKIPPED: &str = "Fix this test and run it, or delete it.";
const FOCUSED: &str = "Remove the focus so the whole suite runs.";
const ANY: &str = "Use the real type. For outside data, parse `unknown` with a schema.";
const ENVIRONMENT: &str =
    "Read the environment once in a config or settings module and pass the typed value in.";
const BARE_EXCEPT: &str = "Name the exceptions you expect. A bare except also catches Ctrl-C.";

const fn ban(
    languages: &'static [&'static str],
    rule: Rule,
    tokens: &'static [&'static str],
    message: &'static str,
) -> Ban {
    Ban {
        languages,
        tokens,
        rule,
        message,
    }
}

static BANS: &[Ban] = &[
    ban(PYTHON, Rule::Debug, &["breakpoint", "(", ")"], DEBUG),
    ban(PYTHON, Rule::Debug, &["import", "pdb"], DEBUG),
    ban(PYTHON, Rule::Debug, &["import", "ipdb"], DEBUG),
    ban(RUST, Rule::Debug, &["dbg", "!"], DEBUG),
    ban(TYPESCRIPT, Rule::Debug, &["console", ".", "log"], DEBUG),
    ban(TYPESCRIPT, Rule::Debug, &["debugger", ";"], DEBUG),
    ban(RUST, Rule::Placeholder, &["todo", "!"], PLACEHOLDER),
    ban(
        RUST,
        Rule::Placeholder,
        &["unimplemented", "!"],
        PLACEHOLDER,
    ),
    ban(
        PYTHON,
        Rule::SkippedTest,
        &["pytest", ".", "mark", ".", "skip"],
        SKIPPED,
    ),
    ban(
        PYTHON,
        Rule::SkippedTest,
        &["unittest", ".", "skip"],
        SKIPPED,
    ),
    ban(
        TYPESCRIPT,
        Rule::SkippedTest,
        &["it", ".", "skip", "(", STRING],
        SKIPPED,
    ),
    ban(
        TYPESCRIPT,
        Rule::SkippedTest,
        &["test", ".", "skip", "(", STRING],
        SKIPPED,
    ),
    ban(
        TYPESCRIPT,
        Rule::SkippedTest,
        &["describe", ".", "skip", "(", STRING],
        SKIPPED,
    ),
    ban(TYPESCRIPT, Rule::SkippedTest, &["it", ".", "only"], FOCUSED),
    ban(
        TYPESCRIPT,
        Rule::SkippedTest,
        &["test", ".", "only"],
        FOCUSED,
    ),
    ban(
        TYPESCRIPT,
        Rule::SkippedTest,
        &["describe", ".", "only"],
        FOCUSED,
    ),
    ban(GO, Rule::SkippedTest, &["t", ".", "Skip", "("], SKIPPED),
    ban(TYPESCRIPT, Rule::UntypedEscape, &["as", "any"], ANY),
    ban(TYPESCRIPT, Rule::UntypedEscape, &[":", "any"], ANY),
    ban(TYPESCRIPT, Rule::UntypedEscape, &["<", "any", ">"], ANY),
    ban(
        TYPESCRIPT,
        Rule::UntypedEscape,
        &["as", "unknown", "as"],
        ANY,
    ),
    ban(PYTHON, Rule::BroadCatch, &["except", ":"], BARE_EXCEPT),
    ban(
        PYTHON,
        Rule::ScatteredEnvironment,
        &["os", ".", "environ"],
        ENVIRONMENT,
    ),
    ban(
        PYTHON,
        Rule::ScatteredEnvironment,
        &["os", ".", "getenv"],
        ENVIRONMENT,
    ),
    ban(
        TYPESCRIPT,
        Rule::ScatteredEnvironment,
        &["process", ".", "env"],
        ENVIRONMENT,
    ),
    ban(
        RUST,
        Rule::ScatteredEnvironment,
        &["env", ":", ":", "var"],
        ENVIRONMENT,
    ),
    ban(
        GO,
        Rule::ScatteredEnvironment,
        &["os", ".", "Getenv"],
        ENVIRONMENT,
    ),
];

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &[Token],
    findings: &mut Vec<Finding>,
) {
    let place = Place::of(path);
    let bans: Vec<&Ban> = BANS
        .iter()
        .filter(|ban| ban.languages.contains(&syntax.name))
        .filter(|ban| match ban.rule {
            Rule::ScatteredEnvironment => !place.owns_environment,
            Rule::Debug => !(place.prints_output && ban.tokens[0] == "console"),
            _ => true,
        })
        .collect();
    let mut starts = [false; 256];
    for ban in &bans {
        starts[usize::from(ban.tokens[0].as_bytes()[0])] = true;
    }
    for (index, token) in tokens.iter().enumerate() {
        if !starts[usize::from(source[token.start()])] {
            continue;
        }
        let is_member = index > 0 && tokens[index - 1].text(source) == b".";
        let found = bans.iter().find(|ban| {
            !(is_member && ban.tokens[0] != ":") && matches(source, &tokens[index..], ban.tokens)
        });
        if let Some(ban) = found {
            findings.push(Finding {
                rule: ban.rule,
                offset: token.start(),
                message: ban.message.to_owned(),
            });
        }
    }
}

fn matches(source: &[u8], tokens: &[Token], wanted: &[&str]) -> bool {
    tokens.len() >= wanted.len()
        && tokens.iter().zip(wanted).all(|(token, &text)| {
            if text == STRING {
                token.kind == TokenKind::String
            } else {
                token.text(source) == text.as_bytes()
            }
        })
}
