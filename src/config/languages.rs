use std::{collections::BTreeMap, path::Path};

use serde::Deserialize;
use toml::Spanned;
use xfmt_lint::Rule;
use xfmt_syntax::{LANGUAGES, Syntax, for_path};

use super::{
    mistake::Mistake,
    paths::Changes,
    settings::{LimitSettings, changes, unknown_rule},
};

const INDENTED_BY_GOFMT: &str = "Go";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct LanguageSettings {
    format: Option<bool>,
    indent_width: Option<Spanned<i64>>,
    line_width: Option<Spanned<i64>>,
    #[serde(default)]
    limits: LimitSettings,
    #[serde(default)]
    allow: BTreeMap<Spanned<String>, Spanned<String>>,
}

/// What a project changes for all files of a language.
pub(super) struct Language {
    name: &'static str,
    pub(super) changes: Changes,
    pub(super) allowed: Vec<Rule>,
}

pub(super) fn read(
    tables: &BTreeMap<Spanned<String>, LanguageSettings>,
) -> Result<Vec<Language>, Mistake> {
    tables
        .iter()
        .map(|(key, settings)| {
            let mut names = LANGUAGES.iter().map(|syntax| syntax.name);
            let name = names
                .find(|name| key_of(name) == *key.get_ref())
                .ok_or_else(|| Mistake::at(key, unknown_language(key.get_ref())))?;
            let width = settings
                .indent_width
                .as_ref()
                .or(settings.line_width.as_ref());
            if let Some(width) = width.filter(|_| name == INDENTED_BY_GOFMT) {
                let message = "Go has no width to set, because xfmt lays it out as gofmt does.";
                return Err(Mistake::at(width, message.to_owned()));
            }
            Ok(Language {
                name,
                changes: Changes {
                    formats: settings.format,
                    ..changes(
                        settings.indent_width.as_ref(),
                        settings.line_width.as_ref(),
                        &settings.limits,
                    )?
                },
                allowed: allowed(&settings.allow)?,
            })
        })
        .collect()
}

fn allowed(entries: &BTreeMap<Spanned<String>, Spanned<String>>) -> Result<Vec<Rule>, Mistake> {
    let rules = entries.iter().map(|(name, reason)| {
        if reason.get_ref().trim().is_empty() {
            let message = format!("The exception for `{}` needs a reason.", name.get_ref());
            return Err(Mistake::at(reason, message));
        }
        Rule::from_name(name.get_ref()).ok_or_else(|| {
            let message = unknown_rule(name.get_ref(), std::iter::empty());
            Mistake::at(name, message)
        })
    });
    rules.collect()
}

/// Returns the settings for the language of a file. Its name tells the language, unless the
/// caller knows it.
pub(super) fn of<'a>(
    languages: &'a [Language],
    path: &Path,
    syntax: Option<&Syntax>,
) -> Option<&'a Language> {
    if languages.is_empty() {
        return None;
    }
    let name = match syntax {
        Some(syntax) => syntax.name,
        None => for_path(path)?.1.name,
    };
    languages.iter().find(|language| language.name == name)
}

fn key_of(name: &str) -> String {
    match name {
        "C++" => "cpp".to_owned(),
        "C#" => "csharp".to_owned(),
        "Protocol Buffers" => "protobuf".to_owned(),
        _ => name.to_ascii_lowercase(),
    }
}

fn unknown_language(key: &str) -> String {
    let mut names: Vec<_> = LANGUAGES.iter().map(|syntax| key_of(syntax.name)).collect();
    names.sort_unstable();
    names.dedup();
    format!(
        "There is no language called `{key}`. The languages are {}. `typescript` also covers \
         JavaScript, TSX and JSX.",
        names.join(", ")
    )
}
