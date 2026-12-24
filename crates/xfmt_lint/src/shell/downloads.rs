//! Finds programs that a script downloads and runs at once.

use super::{Code, Command, Form, Link, base_name, tools::without_wrappers};

pub(super) const MESSAGE: &str = "This runs whatever the server sends, even half a script when the connection breaks. Save it to a file, compare it with a known hash (`sha256sum --check`), and run the file.";

const DOWNLOADERS: &[&[u8]] = &[b"curl", b"wget"];
const SHELLS: &[&[u8]] = &[b"sh", b"bash", b"zsh", b"dash", b"ash", b"ksh"];
const INTERPRETERS: &[&[u8]] = &[b"python", b"python3", b"node", b"perl", b"ruby", b"php"];
const SUBSTITUTIONS: &[&[u8]] = &[b"$(", b"`", b"<("];
/// How many programs to look through in one pipe.
const LONGEST_PIPE: usize = 8;

/// Returns where the download starts, if a command is one whose result runs.
pub(super) fn find(code: &Code, index: usize, words: &[&[u8]]) -> Option<usize> {
    let command = &code.commands[index];
    let words = without_wrappers(words);
    let (name, rest) = words.split_first()?;
    let name = base_name(name);
    let is_piped = DOWNLOADERS.contains(&name) && command.after == Link::Pipe;
    if is_piped && ends_in_program(code, index) {
        return Some(command.start);
    }
    let runs_argument = SHELLS.contains(&name) || matches!(name, b"eval" | b"source" | b".");
    let argument = rest.iter().find(|word| is_download(word));
    argument
        .filter(|_| runs_argument)
        .map(|word| word.as_ptr() as usize - code.source.as_ptr() as usize)
}

/// Whether a word is replaced by what a download says, as in `"$(curl https://a.b)"`.
fn is_download(word: &[u8]) -> bool {
    let inner = word.strip_prefix(b"\"").unwrap_or(word);
    let command = SUBSTITUTIONS
        .iter()
        .find_map(|open| inner.strip_prefix(*open));
    command.is_some_and(|command| {
        let name = command
            .trim_ascii_start()
            .split(u8::is_ascii_whitespace)
            .next();
        name.is_some_and(|name| DOWNLOADERS.contains(&base_name(name)))
    })
}

fn ends_in_program(code: &Code, index: usize) -> bool {
    let block = code.commands[index].block;
    let rest = code.commands[index + 1..].iter();
    rest.filter(|next| next.block == block)
        .take_while(|next| next.before == Link::Pipe)
        .take(LONGEST_PIPE)
        .any(|next| runs_input(code, next))
}

fn runs_input(code: &Code, command: &Command) -> bool {
    if command.form != Form::Simple {
        return false;
    }
    let words = code.arguments(command).into_iter();
    let words: Vec<_> = words.map(|word| code.text(word)).collect();
    let Some((name, rest)) = without_wrappers(&words).split_first() else {
        return false;
    };
    let name = base_name(name);
    if INTERPRETERS.contains(&name) {
        return matches!(rest.first(), None | Some(&b"-"));
    }
    let is_option = |word: &&&[u8]| word.starts_with(b"-");
    let options = rest.iter().take_while(is_option);
    let has = |flag: u8| {
        options
            .clone()
            .any(|word| !word.starts_with(b"--") && word.contains(&flag))
    };
    let has_only_options = options.clone().count() == rest.len();
    SHELLS.contains(&name) && !has(b'c') && (has(b's') || has_only_options)
}
