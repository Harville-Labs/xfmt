use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZero,
    ops::RangeInclusive,
    path::Path,
    sync::Arc,
};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::{Deserialize, de::IgnoredAny};
use toml::Spanned;
use xfmt_format::Style;
use xfmt_lint::Rule;

use super::{
    Config,
    checks::{self, CheckSettings},
    design::Design,
    hints::{self, Hints},
    languages::{self, LanguageSettings},
    layers::{LayerSettings, Layers},
    mistake::Mistake,
    part::{Allowance, Allowed, OwnNames, Part},
    paths::{Changes, Override, PathSettings},
    version,
};
use crate::endings::Ending;

/// The keys that an `xfmt.toml` in a subfolder can have.
const INNER_KEYS: &[&str] = &[
    "allow",
    "exclude",
    "indent-width",
    "language",
    "limits",
    "line-width",
    "override",
];

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Settings {
    /// Checked before the rest is read.
    #[serde(rename = "required-version")]
    _required_version: Option<IgnoredAny>,
    #[serde(default)]
    safety_comments: bool,
    #[serde(default)]
    pin_by_hash: bool,
    line_endings: Option<Ending>,
    used_elsewhere: hints::List,
    provided_packages: hints::List,
    #[serde(default)]
    design: Design,
    indent_width: Option<Spanned<i64>>,
    line_width: Option<Spanned<i64>>,
    #[serde(default)]
    limits: LimitSettings,
    #[serde(default)]
    exclude: Vec<Spanned<String>>,
    #[serde(default)]
    allow: Vec<AllowSettings>,
    #[serde(default, rename = "override")]
    overrides: Vec<OverrideSettings>,
    #[serde(default, rename = "language")]
    languages: BTreeMap<Spanned<String>, LanguageSettings>,
    #[serde(default, rename = "check")]
    checks: Vec<CheckSettings>,
    #[serde(default, rename = "layer")]
    layers: Vec<LayerSettings>,
    #[serde(default)]
    no_import_cycles: bool,
    #[serde(default)]
    require_types: bool,
    #[serde(default)]
    no_weakened_checks: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct LimitSettings {
    file_lines: Option<NonZero<usize>>,
    component_lines: Option<NonZero<usize>>,
    nesting: Option<NonZero<usize>>,
    function_lines: Option<NonZero<usize>>,
    parameters: Option<NonZero<usize>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct OverrideSettings {
    paths: Spanned<Vec<Spanned<String>>>,
    format: Option<bool>,
    indent_width: Option<Spanned<i64>>,
    line_width: Option<Spanned<i64>>,
    #[serde(default)]
    limits: LimitSettings,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowSettings {
    rule: Spanned<String>,
    paths: Spanned<Vec<Spanned<String>>>,
    reason: Spanned<String>,
}

/// Reads the `xfmt.toml` at the root.
pub(super) fn parse(text: &str) -> Result<Config, Mistake> {
    version::check(text)?;
    let settings: Settings = toml::from_str(text).map_err(Mistake::from)?;
    let names = settings.checks.iter().map(|check| &check.name);
    checks::check_names(names.chain(settings.layers.iter().map(|layer| &layer.name)))?;
    let checks = checks::read(text, &settings.checks)?;
    let layers = Layers::read(text, &settings.layers, settings.no_import_cycles)?;
    let checks: Vec<_> = checks.into_iter().map(Arc::new).collect();
    let names = checks.iter().map(|check| check.name.clone());
    let names = names.chain(layers.notes.iter().map(|layer| layer.name.clone()));
    let names = names.collect();
    Ok(Config {
        keeps_safety_comments: settings.safety_comments,
        guards_checks: settings.no_weakened_checks,
        line_endings: settings.line_endings,
        hints: Hints::read(text, &settings.used_elsewhere, &settings.provided_packages)?,
        part: part(&settings, &names)?,
        design: settings.design.read()?,
        layers,
        defaults: PathSettings {
            pins_by_hash: settings.pin_by_hash,
            requires_types: settings.require_types,
            ..PathSettings::default()
        },
        names,
        checks,
        ..Config::default()
    })
}

/// Reads an `xfmt.toml` in a subfolder. `names` are those of the checks and layers of the project.
pub(super) fn parse_inner(text: &str, names: &OwnNames, root: &Path) -> Result<Part, Mistake> {
    let settings: Settings = toml::from_str(text).map_err(Mistake::from)?;
    let keys: BTreeMap<Spanned<String>, IgnoredAny> =
        toml::from_str(text).map_err(Mistake::from)?;
    let mut keys = keys.keys();
    if let Some(key) = keys.find(|key| !INNER_KEYS.contains(&key.get_ref().as_str())) {
        let message = format!(
            "`{}` holds for the whole repository. Move it to {}.",
            key.get_ref(),
            root.display()
        );
        return Err(Mistake::at(key, message));
    }
    part(&settings, names)
}

/// Reads the settings that can differ from folder to folder.
fn part(settings: &Settings, names: &OwnNames) -> Result<Part, Mistake> {
    Ok(Part {
        changes: changes(
            settings.indent_width.as_ref(),
            settings.line_width.as_ref(),
            &settings.limits,
        )?,
        languages: languages::read(&settings.languages)?,
        overrides: overrides(&settings.overrides)?,
        exclude: Some(globs(&settings.exclude)?),
        allowances: allowances(&settings.allow, names)?,
    })
}

fn overrides(entries: &[OverrideSettings]) -> Result<Vec<Override>, Mistake> {
    let overrides = entries.iter().map(|entry| {
        let changes = Changes {
            formats: entry.format,
            ..changes(
                entry.indent_width.as_ref(),
                entry.line_width.as_ref(),
                &entry.limits,
            )?
        };
        let problem = if entry.paths.get_ref().is_empty() {
            "An `[[override]]` needs at least one path."
        } else if changes == Changes::default() {
            "An `[[override]]` needs a setting to change: `format`, `indent-width`, `line-width` \
             or `limits`."
        } else {
            let paths = globs(entry.paths.get_ref())?;
            return Ok(Override { paths, changes });
        };
        Err(Mistake::at(&entry.paths, problem.to_owned()))
    });
    overrides.collect()
}

fn allowances(entries: &[AllowSettings], names: &OwnNames) -> Result<Vec<Allowance>, Mistake> {
    let allowances = entries.iter().map(|allow| {
        let name = allow.rule.get_ref();
        let rule = match Rule::from_name(name) {
            Some(rule) => Allowed::Rule(rule),
            None if names.contains(name) => Allowed::Own(name.clone()),
            None => {
                let names = names.iter().map(String::as_str);
                return Err(Mistake::at(&allow.rule, unknown_rule(name, names)));
            }
        };
        if allow.reason.get_ref().trim().is_empty() {
            let message = format!("The exception for `{name}` needs a reason.");
            return Err(Mistake::at(&allow.reason, message));
        }
        if allow.paths.get_ref().is_empty() {
            let message = format!("The exception for `{name}` needs at least one path.");
            return Err(Mistake::at(&allow.paths, message));
        }
        let paths = globs(allow.paths.get_ref())?;
        Ok(Allowance { rule, paths })
    });
    allowances.collect()
}

pub(super) fn changes(
    indent_width: Option<&Spanned<i64>>,
    line_width: Option<&Spanned<i64>>,
    limits: &LimitSettings,
) -> Result<Changes, Mistake> {
    Ok(Changes {
        indent_width: indent_width
            .map(|width| within("indent-width", width, &Style::INDENT_WIDTHS))
            .transpose()?,
        line_width: line_width
            .map(|width| within("line-width", width, &Style::LINE_WIDTHS))
            .transpose()?,
        file_lines: limits.file_lines.map(NonZero::get),
        component_lines: limits.component_lines.map(NonZero::get),
        nesting: limits.nesting.map(NonZero::get),
        function_lines: limits.function_lines.map(NonZero::get),
        parameters: limits.parameters.map(NonZero::get),
        ..Changes::default()
    })
}

fn within(
    key: &str,
    value: &Spanned<i64>,
    allowed: &RangeInclusive<usize>,
) -> Result<usize, Mistake> {
    usize::try_from(*value.get_ref())
        .ok()
        .filter(|value| allowed.contains(value))
        .ok_or_else(|| {
            let (least, most) = (allowed.start(), allowed.end());
            let message = format!("`{key}` has to be a number from {least} to {most}.");
            Mistake::at(value, message)
        })
}

pub(super) fn globs(patterns: &[Spanned<String>]) -> Result<Gitignore, Mistake> {
    let mut builder = GitignoreBuilder::new("");
    for pattern in patterns {
        builder
            .add_line(None, pattern.get_ref())
            .map_err(|error| Mistake::at(pattern, error.to_string()))?;
    }
    builder
        .build()
        .map_err(|error| Mistake::whole(error.to_string()))
}

pub(super) fn unknown_rule<'a>(name: &str, own: impl Iterator<Item = &'a str>) -> String {
    let rules = Rule::ALL.iter().map(|rule| rule.name());
    let names: BTreeSet<_> = rules.chain(own).collect();
    let names: Vec<_> = names.into_iter().collect();
    format!(
        "There is no rule called `{name}`. The rules are {}.",
        names.join(", ")
    )
}
