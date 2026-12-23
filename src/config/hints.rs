use std::path::Path;

use ignore::gitignore::Gitignore;
use toml::Spanned;
use xfmt_lint::{Rule, Spot, Summary, name_hash};

use super::{FILE_NAME, covers, mistake::Mistake, settings::globs};

const USED: &str = "used-elsewhere";
const PROVIDED: &str = "provided-packages";

/// What a project says about the world outside its repository, which no check can see.
#[derive(Default)]
pub(crate) struct Hints {
    /// Code that something outside the repository uses.
    used: Vec<Entry<Used>>,
    /// Packages that something other than the project's own list installs.
    provided: Vec<Entry<String>>,
}

struct Entry<T> {
    value: T,
    /// Where it is in the settings.
    spot: Spot,
}

enum Used {
    Name(String),
    Paths(String, Gitignore),
}

/// Values of a setting, and where they are.
pub(super) type List = Option<Spanned<Vec<Spanned<String>>>>;

impl Hints {
    pub(super) fn read(text: &str, used: &List, provided: &List) -> Result<Self, Mistake> {
        let used = entries(text, USED, used, |entry| {
            let value = entry.get_ref();
            if value.contains(['/', '*', '.']) {
                let paths = globs(std::slice::from_ref(entry))?;
                return Ok(Used::Paths(value.clone(), paths));
            }
            let is_name = |byte| matches!(byte, b'_' | b'$') || byte >= 0x80;
            let mut bytes = value.bytes();
            if value.is_empty() || !bytes.all(|byte| byte.is_ascii_alphanumeric() || is_name(byte))
            {
                let message = format!(
                    "`{USED}` takes the names of functions, classes and constants, such as \
                     `render`, and paths, such as `/plugins/`."
                );
                return Err(Mistake::at(entry, message));
            }
            Ok(Used::Name(value.clone()))
        })?;
        let provided = entries(text, PROVIDED, provided, |entry| {
            let value = entry.get_ref();
            if value.is_empty() || value.contains([' ', '*', '=', '<', '>']) {
                let message = format!(
                    "`{PROVIDED}` takes the names of packages as the code imports them, such as \
                     `acme_sdk` or `@acme/sdk`, without a version."
                );
                return Err(Mistake::at(entry, message));
            }
            Ok(value.clone())
        })?;
        Ok(Self { used, provided })
    }

    /// Whether a finding about a name or a package is wrong because of what the project says.
    pub(crate) fn settle(&self, rule: Rule, subject: &str, path: &Path) -> bool {
        match rule {
            Rule::DeadCode | Rule::UnusedFile => self.used.iter().any(|entry| match &entry.value {
                Used::Name(name) => rule == Rule::DeadCode && name == subject,
                Used::Paths(_, paths) => covers(paths, path, false),
            }),
            Rule::UndeclaredPackage => {
                let mut provided = self.provided.iter();
                provided.any(|entry| entry.value == subject)
            }
            _ => false,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.used.is_empty() && self.provided.is_empty()
    }

    /// Finds what the project says about code that isn't there. It has to see the whole project,
    /// as the path of each file from the root and what is in it.
    pub(crate) fn stale(&self, files: &[(&Path, &Summary)]) -> Vec<(Spot, String)> {
        let code = files.iter().copied();
        let files: Vec<_> = code
            .filter(|(path, _)| *path != Path::new(FILE_NAME))
            .collect();
        let used = self.used.iter().filter_map(|entry| {
            let (is_found, message) = match &entry.value {
                Used::Name(name) => {
                    let hash = name_hash(name.as_bytes());
                    let mut files = files.iter();
                    let is_found = files.any(|(_, summary)| summary.mentions.contains(&hash));
                    (is_found, format!("No code here has the name `{name}`."))
                }
                Used::Paths(text, paths) => {
                    let is_found = files.iter().any(|(path, _)| covers(paths, path, false));
                    (is_found, format!("`{text}` matches no code."))
                }
            };
            (!is_found).then_some((entry.spot, message))
        });
        let provided = self.provided.iter().filter_map(|entry| {
            let package = &entry.value;
            let is_from = |from: &str| {
                let rest = from.strip_prefix(package.as_str());
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '.']))
            };
            let mut files = files.iter();
            let is_found = files.any(|(_, summary)| {
                let mut links = summary.links.links.iter();
                links.any(|link| is_from(summary.links.from(link)))
            });
            (!is_found).then(|| (entry.spot, format!("No code here imports `{package}`.")))
        });
        let stale = used.chain(provided);
        stale
            .map(|(spot, message)| (spot, format!("{message} Delete this entry.")))
            .collect()
    }
}

fn entries<T>(
    text: &str,
    key: &str,
    list: &List,
    read: impl Fn(&Spanned<String>) -> Result<T, Mistake>,
) -> Result<Vec<Entry<T>>, Mistake> {
    let Some(list) = list else {
        return Ok(Vec::new());
    };
    if list.get_ref().is_empty() {
        let message = format!("`{key}` is empty. Delete it, or list something.");
        return Err(Mistake::at(list, message));
    }
    let entries = list.get_ref().iter().map(|entry| {
        let value = read(entry)?;
        let spot = spot_of(text, entry);
        Ok(Entry { value, spot })
    });
    entries.collect()
}

/// Where a value of the settings starts.
pub(super) fn spot_of<T>(text: &str, value: &Spanned<T>) -> Spot {
    let before = text.get(..value.span().start).unwrap_or_default();
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    let count = |count| u32::try_from(count).unwrap_or(u32::MAX);
    Spot {
        line: count(before.matches('\n').count() + 1),
        column: count(before[line_start..].chars().count() + 1),
    }
}
