use std::path::Path;

use memchr::memchr;
use xfmt_syntax::{Grammar, Span, Syntax, for_path, shell as shell_syntax};

use crate::shell::Shell;

use super::{
    lines::{indent, lines, without_comment},
    script::Script,
};

const SHELLS: &[&str] = &["sh", "ash", "bash", "dash", "zsh"];

/// The keys of a GitLab CI job whose value is a shell script.
const SCRIPTS: &[&[u8]] = &[b"script", b"before_script", b"after_script"];

/// Adds the comments in the `|` blocks of a YAML file that hold a script or a file.
pub(super) fn comments(path: &Path, source: &[u8], shell: &mut Shell, spans: &mut Vec<Span>) {
    if memchr(b'|', source).is_none() {
        return;
    }
    let known = spans.len();
    let mut place = Place {
        is_gitlab: is_gitlab(path),
        ..Place::default()
    };
    let mut block: Option<Block> = None;
    let mut script = Script::default();
    for (start, line) in lines(source) {
        if let Some(open) = &block {
            if line.trim_ascii().is_empty() || indent(line) > open.indent {
                script.push(start, line);
                continue;
            }
            script.read(open.language, shell, spans);
        }
        block = place.enter(line);
    }
    if let Some(open) = block {
        script.read(open.language, shell, spans);
    }
    if spans.len() > known {
        spans.sort_by_key(|span| span.start);
    }
}

fn is_gitlab(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    let is_named = name
        .is_some_and(|name| name.ends_with(".gitlab-ci.yml") || name.ends_with(".gitlab-ci.yaml"));
    is_named || path.iter().any(|folder| folder == ".gitlab")
}

struct Block {
    /// The column that its text is to the right of.
    indent: usize,
    /// What it is written in, unless only its first line can tell.
    language: Option<&'static Syntax>,
}

/// What the lines above say about the next block.
#[derive(Default)]
struct Place<'a> {
    is_gitlab: bool,
    /// The key that the items of a list belong to.
    list: &'a [u8],
    /// The last item, if it is plain text.
    item: &'a [u8],
    /// The language of the next item, after `sh -c` or the like.
    runs: Option<&'static Syntax>,
}

impl<'a> Place<'a> {
    fn enter(&mut self, line: &'a [u8]) -> Option<Block> {
        let mut column = indent(line);
        let mut dash = None;
        while line[column..].starts_with(b"- ") {
            dash = Some(column);
            column += 2 + indent(&line[column + 2..]);
        }
        let rest = without_comment(line[column..].trim_ascii());
        if rest.is_empty() || rest.starts_with(b"#") {
            return None;
        }
        if let Some((key, value)) = key_and_value(rest) {
            return self.enter_key(key, value, column);
        }
        let dash = dash?;
        if is_block(rest) {
            let is_script = self.is_gitlab || SCRIPTS.contains(&self.list);
            let language = self.runs.take().or_else(|| shell_if(is_script));
            return Some(Block {
                indent: dash,
                language,
            });
        }
        self.runs = runner(self.item, unquoted(rest));
        self.item = unquoted(rest);
        None
    }

    fn enter_key(&mut self, key: &'a [u8], value: &'a [u8], column: usize) -> Option<Block> {
        if key != b"args" {
            self.runs = None;
        }
        self.item = b"";
        if is_block(value) {
            let is_script = self.is_gitlab && SCRIPTS.contains(&key);
            return Some(Block {
                indent: column,
                language: shell_if(is_script).or_else(|| language_of_file(key)),
            });
        }
        if without_anchor(value).is_empty() {
            self.list = key;
        } else if let Some(items) = value.strip_prefix(b"[") {
            let items = items.strip_suffix(b"]").unwrap_or(items);
            for item in items.split(|&byte| byte == b',') {
                let item = unquoted(item.trim_ascii());
                self.runs = runner(self.item, item);
                self.item = item;
            }
        }
        None
    }
}

fn shell_if(is_script: bool) -> Option<&'static Syntax> {
    shell_syntax()
        .filter(|_| is_script)
        .map(|(_, syntax)| syntax)
}

/// The language of the text after `sh -c`, `python3 -c` and the like.
fn runner(program: &[u8], flag: &[u8]) -> Option<&'static Syntax> {
    let is_flag = flag.starts_with(b"-") && !flag.starts_with(b"--") && flag.ends_with(b"c");
    is_flag.then(|| language_of_program(program)).flatten()
}

fn language_of_program(program: &[u8]) -> Option<&'static Syntax> {
    let program = std::str::from_utf8(program).ok()?;
    let name = program.rsplit('/').next()?;
    if SHELLS.contains(&name) {
        return shell_if(true);
    }
    let is_python = name.starts_with("python");
    is_python.then(|| language_of_file(b"a.py")).flatten()
}

/// The language of the program that a `#!` line names.
pub(super) fn language_of_shebang(text: &[u8]) -> Option<&'static Syntax> {
    let line = lines(text.strip_prefix(b"#!")?).next()?.1;
    let mut words = line
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty());
    let program = words.next()?;
    if program.ends_with(b"/env") {
        return language_of_program(words.find(|word| !word.starts_with(b"-"))?);
    }
    language_of_program(program)
}

/// The language of a file whose name is a key, as in a `ConfigMap`.
fn language_of_file(name: &[u8]) -> Option<&'static Syntax> {
    let (_, syntax) = for_path(Path::new(std::str::from_utf8(name).ok()?))?;
    let is_read_alone = !matches!(syntax.grammar, Grammar::Component(_)) && syntax.name != "Go";
    is_read_alone.then_some(syntax)
}

fn key_and_value(text: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = memchr(b':', text)?;
    let value = &text[colon + 1..];
    if !value.is_empty() && !value.starts_with(b" ") {
        return None;
    }
    let key = unquoted(text[..colon].trim_ascii_end());
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || b"_-./".contains(byte);
    let is_key = !key.is_empty() && key.iter().all(is_name);
    is_key.then_some((key, value.trim_ascii()))
}

fn unquoted(text: &[u8]) -> &[u8] {
    let inside = |quote: &[u8]| text.strip_prefix(quote)?.strip_suffix(quote);
    inside(b"\"").or_else(|| inside(b"'")).unwrap_or(text)
}

/// Whether the lines below are text whose line ends count. In a `>` block, a `#` can take the
/// lines after it too, so its comments aren't read.
fn is_block(value: &[u8]) -> bool {
    let is_option = |byte: &u8| matches!(byte, b'+' | b'-') || byte.is_ascii_digit();
    let options = without_anchor(value).strip_prefix(b"|");
    options.is_some_and(|options| options.iter().all(is_option))
}

fn without_anchor(value: &[u8]) -> &[u8] {
    if !value.starts_with(b"&") {
        return value;
    }
    let end = memchr(b' ', value).unwrap_or(value.len());
    value[end..].trim_ascii_start()
}
