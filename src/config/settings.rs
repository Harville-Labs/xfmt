use std::{collections::BTreeSet, num::NonZero, ops::RangeInclusive};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::{Deserialize, de::IgnoredAny};
use toml::Spanned;
use xfmt_format::Style;
use xfmt_lint::Rule;

use super::{
    Allowance, Config,
    hints::{self, Hints},
    mistake::Mistake,
    paths::{Changes, Override, PathSettings},
    version,
};
use crate::endings::Ending;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Settings {
    /// Checked before the rest is read.
    #[serde(rename = "required-version")]
    _required_version: Option<IgnoredAny>,
    #[serde(default)]
    safety_comments: bool,
    line_endings: Option<Ending>,
    used_elsewhere: hints::List,
    provided_packages: hints::List,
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
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct LimitSettings {
    file_lines: Option<NonZero<usize>>,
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

pub(crate) fn parse(text: &str) -> Result<Config, Mistake> {
    version::check(text)?;
    let settings: Settings = toml::from_str(text).map_err(Mistake::from)?;
    let top = changes(
        settings.indent_width.as_ref(),
        settings.line_width.as_ref(),
        &settings.limits,
    )?;
    let mut defaults = PathSettings::default();
    top.apply(&mut defaults);
    let overrides = settings
        .overrides
        .iter()
        .map(|entry| {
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
                "An `[[override]]` needs a setting to change: `format`, `indent-width`, \
                 `line-width` or `limits`."
            } else {
                let paths = globs(entry.paths.get_ref())?;
                return Ok(Override { paths, changes });
            };
            Err(Mistake::at(&entry.paths, problem.to_owned()))
        })
        .collect::<Result<_, Mistake>>()?;
    let exclude = globs(&settings.exclude)?;
    let allowances = settings
        .allow
        .iter()
        .map(|allow| {
            let name = allow.rule.get_ref();
            let rule = Rule::from_name(name)
                .ok_or_else(|| Mistake::at(&allow.rule, unknown_rule(name)))?;
            if allow.reason.get_ref().trim().is_empty() {
                let message = format!("The exception for `{name}` needs a reason.");
                return Err(Mistake::at(&allow.reason, message));
            }
            if allow.paths.get_ref().is_empty() {
                let message = format!("The exception for `{name}` needs at least one path.");
                return Err(Mistake::at(&allow.paths, message));
            }
            Ok(Allowance {
                rule,
                paths: globs(allow.paths.get_ref())?,
            })
        })
        .collect::<Result<_, Mistake>>()?;
    Ok(Config {
        keeps_safety_comments: settings.safety_comments,
        line_endings: settings.line_endings,
        hints: Hints::read(text, &settings.used_elsewhere, &settings.provided_packages)?,
        defaults,
        overrides,
        exclude: Some(exclude),
        allowances,
        ..Config::default()
    })
}

fn changes(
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
    builder.build().map_err(|error| Mistake {
        range: 0..0,
        message: error.to_string(),
        excerpt: None,
    })
}

fn unknown_rule(name: &str) -> String {
    let names: BTreeSet<_> = Rule::ALL.iter().map(|rule| rule.name()).collect();
    let names: Vec<_> = names.into_iter().collect();
    format!(
        "There is no rule called `{name}`. The rules are {}.",
        names.join(", ")
    )
}
