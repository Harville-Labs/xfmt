use std::path::Path;

use memchr::memmem;

use crate::{Finding, shell::Shell};

use super::{
    lines::{indent, key_and_value, lines, unquoted, without_anchor, without_comment},
    script::Script,
};

/// The keys of a job, or of a step in `run`, whose value is a shell script.
const SCRIPTS: &[&[u8]] = &[b"script", b"before_script", b"after_script"];

/// Keys that say what a file with a `script` is for, if its name doesn't.
const JOB_KEYS: &[&[u8]] = &[
    b"stage",
    b"stages",
    b"before_script",
    b"after_script",
    b"extends",
    b"func",
];
const NAMES: &[&str] = &[".gitlab-ci.yml", ".gitlab-ci.yaml"];
const FUNCTIONS: &[&str] = &["func.yml", "step.yml"];

pub(super) fn is_pipeline(path: &Path, source: &[u8]) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    let is_named = name.is_some_and(|name| {
        FUNCTIONS.contains(&name) || NAMES.iter().any(|ending| name.ends_with(ending))
    });
    if is_named || path.iter().any(|folder| folder == ".gitlab") {
        return true;
    }
    memmem::find(source, b"script:").is_some()
        && lines(source).any(|(_, line)| {
            let line = line.trim_ascii();
            let line = line.strip_prefix(b"- ").unwrap_or(line);
            key_and_value(line).is_some_and(|(key, _)| JOB_KEYS.contains(&key))
        })
}

/// Whether a key holds shell commands: a script, or a hidden list that jobs share by an anchor.
pub(super) fn holds_commands(key: &[u8]) -> bool {
    SCRIPTS.contains(&key) || key.starts_with(b".")
}

/// Checks the scripts of each job. The items of a list run in one shell, so they are one script.
pub(super) fn check(path: &Path, source: &[u8], shell: &mut Shell, findings: &mut Vec<Finding>) {
    let mut script = Script::default();
    let mut in_list = false;
    let mut open: Option<Text> = None;
    for (start, line) in lines(source) {
        let is_blank = line.trim_ascii().is_empty();
        if let Some(text) = &open {
            if is_blank || indent(line) > text.indent {
                text.style.push(&mut script, start, line);
                continue;
            }
            script.end_command();
            open = None;
        }
        let mut column = indent(line);
        let mut dash = None;
        while line[column..].starts_with(b"- ") {
            dash = Some(column);
            column += 2 + indent(&line[column + 2..]);
        }
        let rest = line[column..].trim_ascii();
        if rest.is_empty() || rest.starts_with(b"#") {
            continue;
        }
        if let Some((key, value)) = key_and_value(rest) {
            script.check(path, shell, findings);
            let is_script = holds_commands(key);
            in_list = is_script && without_anchor(without_comment(value)).is_empty();
            if is_script && !in_list && SCRIPTS.contains(&key) {
                let at = start + column + rest.len() - value.len();
                open = Some(Text::open(&mut script, at, value, column));
            }
        } else if let Some(dash) = dash.filter(|_| in_list) {
            open = Some(Text::open(&mut script, start + column, rest, dash));
        }
    }
    script.end_command();
    script.check(path, shell, findings);
}

/// A command, which goes on in the lines that are further to the right.
struct Text {
    indent: usize,
    style: Style,
}

#[derive(Clone, Copy)]
enum Style {
    /// The lines of a `|` block.
    Lines,
    /// YAML puts the lines together.
    Folded,
    /// Its lines would have to be changed to read them, or aren't here, as with `!reference`.
    Unread,
}

impl Text {
    /// Starts to read the text at a place in the file.
    fn open(script: &mut Script, at: usize, text: &[u8], indent: usize) -> Self {
        let value = without_anchor(text);
        let at = at + text.len() - value.len();
        let style = match value.first() {
            Some(b'|') => Style::Lines,
            Some(b'>') => Style::Folded,
            None | Some(b'!' | b'*' | b'[' | b'{') => Style::Unread,
            Some(quote @ (b'"' | b'\'')) => {
                let inner = unquoted(value);
                let is_whole = inner.len() < value.len();
                if is_whole && !inner.iter().any(|byte| byte == quote || *byte == b'\\') {
                    script.append(at + 1, inner);
                }
                Style::Unread
            }
            Some(_) => {
                script.append(at, without_comment(value));
                Style::Folded
            }
        };
        Self { indent, style }
    }
}

impl Style {
    fn push(self, script: &mut Script, start: usize, line: &[u8]) {
        match self {
            Self::Lines => script.push(start, line),
            Self::Folded => script.append(start + indent(line), line.trim_ascii()),
            Self::Unread => {}
        }
    }
}
