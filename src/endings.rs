use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use ignore::WalkState;
use memchr::{memchr, memchr_iter, memmem};
use serde::Deserialize;
use xfmt_syntax::{Kind, Span, Syntax};

use crate::{
    config::{self, Config},
    protected, select,
};

/// How the lines of a file end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Ending {
    Lf,
    Crlf,
}

impl Ending {
    /// Returns the ending of the first line, or `None` if there is only one line.
    pub(crate) fn of(source: &[u8]) -> Option<Self> {
        memchr(b'\n', source).map(|at| Self::at(source, at))
    }

    fn at(source: &[u8], newline: usize) -> Self {
        if newline > 0 && source[newline - 1] == b'\r' {
            Self::Crlf
        } else {
            Self::Lf
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }

    /// Returns a text whose lines end with LF as one whose lines end this way.
    pub(crate) fn write(self, unix: &[u8]) -> Vec<u8> {
        if self == Self::Lf {
            return unix.to_vec();
        }
        let mut out = Vec::with_capacity(unix.len() + memchr_iter(b'\n', unix).count());
        for line in unix.split_inclusive(|&byte| byte == b'\n') {
            match line.strip_suffix(b"\n") {
                Some(line) => {
                    out.extend_from_slice(line);
                    out.extend_from_slice(b"\r\n");
                }
                None => out.extend_from_slice(line),
            }
        }
        out
    }
}

/// How many files of a project end their lines each way.
#[derive(Default)]
pub(crate) struct Votes {
    lf: AtomicUsize,
    crlf: AtomicUsize,
}

impl Votes {
    pub(crate) fn add(&self, syntax: &Syntax, ending: Option<Ending>) {
        if is_always_unix(syntax) {
            return;
        }
        match ending {
            Some(Ending::Lf) => self.lf.fetch_add(1, Ordering::Relaxed),
            Some(Ending::Crlf) => self.crlf.fetch_add(1, Ordering::Relaxed),
            None => return,
        };
    }

    pub(crate) fn winner(&self) -> Ending {
        if self.crlf.load(Ordering::Relaxed) > self.lf.load(Ordering::Relaxed) {
            Ending::Crlf
        } else {
            Ending::Lf
        }
    }
}

/// A shell reads a carriage return as part of the command, and gofmt always writes LF.
pub(crate) fn is_always_unix(syntax: &Syntax) -> bool {
    matches!(syntax.name, "Shell" | "Zsh" | "Go")
}

/// Turns CRLF into LF. Returns `false`, and changes nothing, if that could lose something: a
/// carriage return on its own, or a script that uses both endings on purpose.
pub(crate) fn make_unix(syntax: &Syntax, source: &mut Vec<u8>) -> bool {
    let returns = memchr_iter(b'\r', source).count();
    let breaks = memmem::find_iter(source, b"\r\n").count();
    if returns != breaks {
        return false;
    }
    if is_always_unix(syntax) && breaks != memchr_iter(b'\n', source).count() {
        return false;
    }
    source.retain(|&byte| byte != b'\r');
    true
}

/// Whether the text has a string that spans lines, in a language where the line breaks inside it
/// reach the program as they are in the file.
pub(crate) fn are_part_of_a_string(syntax: &Syntax, source: &[u8], spans: &[Span]) -> bool {
    match syntax.name {
        "Python" | "TypeScript" | "Rust" | "Java" | "Kotlin" | "Lua" | "YAML" | "TOML" | "HTML"
        | "XML" | "CSS" | "JSON" | "Svelte" | "Vue" | "Shell" | "Zsh" | "Go" => false,
        "Dockerfile" | "HCL" | "Terraform" => memmem::find(source, b"<<").is_some(),
        _ => spans.iter().any(|span| {
            span.kind == Kind::String && memchr(b'\n', &source[span.start..span.end]).is_some()
        }),
    }
}

/// Finds places of a text with LF in the same text as it was, with carriage returns. The places
/// must come in order.
pub(crate) struct Places<'a> {
    text: &'a [u8],
    at: usize,
    unix_at: usize,
}

impl<'a> Places<'a> {
    pub(crate) fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            at: 0,
            unix_at: 0,
        }
    }

    pub(crate) fn find(&mut self, unix_offset: usize) -> usize {
        if unix_offset < self.unix_at {
            *self = Self::new(self.text);
        }
        while self.at < self.text.len() && self.unix_at < unix_offset {
            self.unix_at += usize::from(self.text[self.at] != b'\r');
            self.at += 1;
        }
        self.at
    }
}

/// Returns the ending that a run on these paths uses, if it can be told before the run: from the
/// settings, or from the rest of the project when the paths are only a part of it.
pub(crate) fn wanted(paths: &[PathBuf], config: &Config) -> Option<Ending> {
    if config.line_endings.is_some() {
        return config.line_endings;
    }
    let first = paths.first()?.canonicalize().ok()?;
    let root = config::project_root(&first)?;
    let covers_project = paths
        .iter()
        .any(|path| path.canonicalize().is_ok_and(|path| path == root));
    if covers_project {
        return None;
    }
    count(root)
}

fn count(root: &Path) -> Option<Ending> {
    let paths = [root.to_owned()];
    let config = Arc::new(Config::load(&paths).ok()?);
    let mut builder = select::walker(&paths, &config, &Arc::default(), |_| true)?;
    let votes = Votes::default();
    builder.threads(std::thread::available_parallelism().map_or(1, usize::from));
    builder.build_parallel().run(|| {
        let (votes, config) = (&votes, &config);
        let mut line = Vec::new();
        Box::new(move |entry| {
            if let Ok(entry) = entry
                && let Some((_, syntax)) = select::language(&entry, config)
                && !is_always_unix(syntax)
                && let Ok(file) = File::open(entry.path())
                && file
                    .metadata()
                    .is_ok_and(|file| !protected::is_data(file.len(), syntax))
            {
                line.clear();
                if BufReader::with_capacity(512, file)
                    .read_until(b'\n', &mut line)
                    .is_ok()
                {
                    votes.add(syntax, Ending::of(&line));
                }
            }
            WalkState::Continue
        })
    });
    Some(votes.winner())
}

#[cfg(test)]
mod tests {
    use super::{Ending, Places};

    #[test]
    fn places_are_found_in_the_text_with_carriage_returns() {
        let mut places = Places::new(b"ab\r\nc\nd\r\ne");
        assert_eq!(places.find(0), 0);
        assert_eq!(places.find(2), 2);
        assert_eq!(places.find(3), 4);
        assert_eq!(places.find(5), 6);
        assert_eq!(places.find(7), 9);
        assert_eq!(places.find(1), 1);
    }

    #[test]
    fn the_last_line_keeps_its_missing_ending() {
        assert_eq!(Ending::Crlf.write(b"a\n\nb"), b"a\r\n\r\nb");
        assert_eq!(Ending::Lf.write(b"a\nb"), b"a\nb");
    }
}
