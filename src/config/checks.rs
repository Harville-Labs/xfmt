use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;
use toml::Spanned;
use xfmt_lint::{Forbidden, Linter, Rule};
use xfmt_syntax::{Syntax, for_path};

use super::{hints::spot_of, mistake::Mistake, settings::globs};
use crate::check::{Check, Kind, Program};

/// How long a program may take without a `timeout` of its own.
const TIME_LIMIT: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct CheckSettings {
    pub(super) name: Spanned<String>,
    message: Option<Spanned<String>>,
    paths: Option<Spanned<Vec<Spanned<String>>>>,
    forbid: Option<Spanned<Texts>>,
    forbid_import: Option<Spanned<Texts>>,
    run: Option<Spanned<Texts>>,
    fix: Option<Spanned<Texts>>,
    directory: Option<Spanned<String>>,
    timeout: Option<Spanned<u32>>,
    bad: Option<Spanned<Texts>>,
    good: Option<Spanned<Texts>>,
}

/// One text or a list of them.
#[derive(Deserialize)]
#[serde(untagged, expecting = "expected a string or a list of strings")]
enum Texts {
    One(String),
    Many(Vec<String>),
}

impl Texts {
    fn list(&self) -> Vec<&str> {
        match self {
            Self::One(text) => vec![text],
            Self::Many(texts) => texts.iter().map(String::as_str).collect(),
        }
    }
}

type Reader = fn(&mut Linter, &[&str], &[&'static Syntax]) -> Result<Forbidden, String>;

pub(super) fn read(text: &str, settings: &[CheckSettings]) -> Result<Vec<Check>, Mistake> {
    let mut checks: Vec<Check> = Vec::new();
    let mut linter = Linter::default();
    for entry in settings {
        checks.push(entry.read(text, &mut linter)?);
    }
    Ok(checks)
}

/// Fails if checks and layers don't have names of their own.
pub(super) fn check_names<'a>(
    names: impl Iterator<Item = &'a Spanned<String>>,
) -> Result<(), Mistake> {
    let mut seen = HashSet::new();
    for spanned in names {
        let name = spanned.get_ref();
        let problem = if !is_kebab_case(name) {
            "has to be in lower case, with `-` between the words"
        } else if name == crate::file::FORMAT || Rule::from_name(name).is_some() {
            "is the name of a rule in xfmt. Choose another"
        } else if !seen.insert(name) {
            "is the name of two checks. Give each its own"
        } else {
            continue;
        };
        return Err(Mistake::at(spanned, format!("`{name}` {problem}.")));
    }
    Ok(())
}

fn is_kebab_case(name: &str) -> bool {
    let is_word = |word: &str| {
        let mut bytes = word.bytes();
        !word.is_empty() && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    name.split('-').all(is_word)
}

impl CheckSettings {
    fn read(&self, text: &str, linter: &mut Linter) -> Result<Check, Mistake> {
        let message = self.text()?;
        if self.run.is_none() {
            let directory = self
                .directory
                .as_ref()
                .map(|value| ("directory", value.span()));
            let timeout = self.timeout.as_ref().map(|value| ("timeout", value.span()));
            let fix = self.fix.as_ref().map(|value| ("fix", value.span()));
            if let Some((key, span)) = directory.or(timeout).or(fix) {
                let message = format!("Only a check with `run` has a `{key}`. Delete it.");
                return Err(Mistake::at(&Spanned::new(span, ()), message));
            }
        }
        let kind = match (&self.forbid, &self.forbid_import, &self.run) {
            (Some(patterns), None, None) => {
                Kind::Code(self.forbidden(linter, patterns, Forbidden::code)?)
            }
            (None, Some(modules), None) => {
                let read: Reader = |_, modules, languages| Forbidden::modules(modules, languages);
                Kind::Code(self.forbidden(linter, modules, read)?)
            }
            (None, None, Some(program)) => Kind::Script {
                run: self.program(program)?,
                fix: self.fix.as_ref().map(|fix| self.program(fix)).transpose()?,
            },
            _ => {
                let message = format!(
                    "`{}` needs one of `forbid`, `forbid-import` and `run`.",
                    self.name.get_ref()
                );
                return Err(Mistake::at(&self.name, message));
            }
        };
        let paths = self.paths.as_ref();
        let paths = paths.map(|paths| globs(&with_folders(paths.get_ref())));
        Ok(Check {
            name: self.name.get_ref().clone(),
            message: message.to_owned(),
            spot: spot_of(text, &self.name),
            paths: paths.transpose()?,
            allowed: Vec::new(),
            kind,
            has_file: false.into(),
        })
    }

    fn program(&self, program: &Spanned<Texts>) -> Result<Program, Mistake> {
        if let Some(examples) = self.bad.as_ref().or(self.good.as_ref()) {
            let message = "Only `forbid` and `forbid-import` have examples. Test the script \
                           itself, and delete this."
                .to_owned();
            return Err(Mistake::at(examples, message));
        }
        let (words, command) = match program.get_ref() {
            Texts::One(text) if text.trim().contains(char::is_whitespace) => {
                let words = ["sh", "-c", text.trim()].map(str::to_owned);
                (words.to_vec(), Some(text.trim().to_owned()))
            }
            Texts::One(text) => (vec![text.trim().to_owned()], None),
            Texts::Many(words) => (words.clone(), None),
        };
        if words.first().is_none_or(String::is_empty) {
            let message = "Write a command, such as `uv run ty check`, or name a script, such as \
                           `scripts/check-names.sh`."
                .to_owned();
            return Err(Mistake::at(program, message));
        }
        Ok(Program {
            words,
            command,
            folder: self.folder()?,
            limit: self.limit()?,
        })
    }

    fn folder(&self) -> Result<PathBuf, Mistake> {
        let Some(directory) = &self.directory else {
            return Ok(PathBuf::new());
        };
        let folder = Path::new(directory.get_ref().trim_start_matches('/'));
        if folder
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        {
            let message = "`directory` is a folder below the root of the repository.".to_owned();
            return Err(Mistake::at(directory, message));
        }
        Ok(folder.to_owned())
    }

    fn limit(&self) -> Result<Duration, Mistake> {
        match &self.timeout {
            Some(timeout) if *timeout.get_ref() == 0 => {
                let message = "`timeout` is a number of seconds, from 1.".to_owned();
                Err(Mistake::at(timeout, message))
            }
            Some(timeout) => Ok(Duration::from_secs((*timeout.get_ref()).into())),
            None => Ok(TIME_LIMIT),
        }
    }

    /// Reads what to print. The output of a program can speak for itself.
    fn text(&self) -> Result<&str, Mistake> {
        let text = self.message.as_ref().map(|text| text.get_ref().trim());
        match (text, &self.message) {
            (Some(""), Some(message)) => {
                let text = "Say in `message` what to do instead.".to_owned();
                Err(Mistake::at(message, text))
            }
            (None, _) if self.run.is_none() => {
                let name = self.name.get_ref();
                let text = format!("`{name}` needs a `message` that says what to do instead.");
                Err(Mistake::at(&self.name, text))
            }
            (text, _) => Ok(text.unwrap_or_default()),
        }
    }

    /// Reads what the check forbids, and proves it with the examples.
    fn forbidden(
        &self,
        linter: &mut Linter,
        wanted: &Spanned<Texts>,
        read: Reader,
    ) -> Result<Forbidden, Mistake> {
        let name = self.name.get_ref();
        let places = self.places()?;
        let mut languages: Vec<&'static Syntax> = Vec::new();
        for (_, syntax) in &places {
            if !languages.iter().any(|known| std::ptr::eq(*known, *syntax)) {
                languages.push(syntax);
            }
        }
        let texts = wanted.get_ref().list();
        if texts.is_empty() {
            let message = format!("`{name}` forbids nothing.");
            return Err(Mistake::at(wanted, message));
        }
        let at_wanted = |message| Mistake::at(wanted, message);
        let whole = read(linter, &texts, &languages).map_err(at_wanted)?;
        let (Some(bad), Some(good)) = (&self.bad, &self.good) else {
            let message = format!(
                "`{name}` needs `bad` and `good`: code that it has to report, and code that it \
                 may not. Every run tests both."
            );
            return Err(Mistake::at(&self.name, message));
        };
        for (path, syntax) in &places {
            let language = syntax.name;
            for example in bad.get_ref().list() {
                if !linter.breaks(path, syntax, example, &whole) {
                    let message = format!(
                        "`{name}` doesn't report its `bad` example in {language}: `{example}`"
                    );
                    return Err(Mistake::at(bad, message));
                }
            }
            for example in good.get_ref().list() {
                if linter.breaks(path, syntax, example, &whole) {
                    let message =
                        format!("`{name}` reports its `good` example in {language}: `{example}`");
                    return Err(Mistake::at(good, message));
                }
            }
        }
        for text in texts.iter().copied().filter(|_| texts.len() > 1) {
            let one = read(linter, &[text], &languages).map_err(at_wanted)?;
            let mut examples = bad.get_ref().list().into_iter();
            let is_proven = examples.any(|example| {
                let mut places = places.iter();
                places.any(|(path, syntax)| linter.breaks(path, syntax, example, &one))
            });
            if !is_proven {
                let message = format!("No `bad` example of `{name}` has `{text}` in it. Add one.");
                return Err(Mistake::at(bad, message));
            }
        }
        Ok(whole)
    }

    /// Returns a file that each path could match, with its language.
    fn places(&self) -> Result<Vec<(PathBuf, &'static Syntax)>, Mistake> {
        let name = self.name.get_ref();
        let example = "such as `src/**/*.py`";
        let Some(paths) = &self.paths else {
            let message = format!("`{name}` needs `paths`, {example}.");
            return Err(Mistake::at(&self.name, message));
        };
        let wanted = paths.get_ref().iter();
        let wanted = wanted.filter(|path| !path.get_ref().starts_with('!'));
        let places = wanted.map(|path| {
            let written = Path::new(path.get_ref());
            let (_, syntax) = for_path(written).ok_or_else(|| {
                let message = format!(
                    "`{}` doesn't say which language to read. End it with one kind of file, \
                     {example}, and list a path for each kind.",
                    path.get_ref()
                );
                Mistake::at(path, message)
            })?;
            Ok((example_of(written), syntax))
        });
        let places = places.collect::<Result<Vec<_>, Mistake>>()?;
        if places.is_empty() {
            let message = format!("`{name}` needs a path to look at, {example}.");
            return Err(Mistake::at(paths, message));
        }
        Ok(places)
    }
}

/// Makes a folder after a `!` stand for the files in it too. In a `.gitignore`, it doesn't leave
/// out a file that another line names by its extension.
fn with_folders(paths: &[Spanned<String>]) -> Vec<Spanned<String>> {
    let with_files = paths.iter().flat_map(|path| {
        let folder = path.get_ref().strip_prefix('!');
        let files = folder.map(|folder| {
            let folder = folder.trim_end_matches('/');
            let start = if folder.contains('/') { "" } else { "**/" };
            Spanned::new(path.span(), format!("!{start}{folder}/**"))
        });
        std::iter::once(path.clone()).chain(files)
    });
    with_files.collect()
}

/// Turns `/src/**/*.py` into `src/example.py`.
fn example_of(path: &Path) -> PathBuf {
    let is_plain = |name: &&str| !name.contains(['*', '?', '[']);
    let names = path.iter().filter_map(|name| name.to_str());
    let folders = path.parent().map_or(0, |parent| parent.iter().count());
    let folder: PathBuf = names
        .take(folders)
        .take_while(is_plain)
        .filter(|name| *name != "/")
        .collect();
    let name = path.file_name().and_then(|name| name.to_str());
    let name = name.unwrap_or_default();
    folder.join(match name.rsplit_once('.') {
        Some((_, extension)) if !is_plain(&name) => format!("example.{extension}"),
        _ => name.to_owned(),
    })
}
