use std::{collections::BTreeSet, num::NonZero, ops::RangeInclusive, path::PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Deserialize;
use toml::Spanned;
use xfmt_format::Style;
use xfmt_lint::{Limits, Rule};

use super::{Allowance, Config, Target, mistake::Mistake};
use crate::endings::Ending;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Settings {
    #[serde(default)]
    safety_comments: bool,
    line_endings: Option<Ending>,
    indent_width: Option<Spanned<i64>>,
    line_width: Option<Spanned<i64>>,
    #[serde(default)]
    limits: LimitSettings,
    #[serde(default)]
    exclude: Vec<Spanned<String>>,
    #[serde(default)]
    allow: Vec<AllowSettings>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct LimitSettings {
    file_lines: Option<NonZero<usize>>,
    nesting: Option<NonZero<usize>>,
    function_lines: Option<NonZero<usize>>,
    parameters: Option<NonZero<usize>>,
}

impl LimitSettings {
    fn limits(&self) -> Limits {
        let default = Limits::default();
        Limits {
            file_lines: self.file_lines.map_or(default.file_lines, NonZero::get),
            nesting: self.nesting.map_or(default.nesting, NonZero::get),
            function_lines: self
                .function_lines
                .map_or(default.function_lines, NonZero::get),
            parameters: self.parameters.map_or(default.parameters, NonZero::get),
            ..default
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowSettings {
    rule: Spanned<String>,
    paths: Spanned<Vec<Spanned<String>>>,
    reason: Spanned<String>,
}

pub(crate) fn parse(text: &str, root: PathBuf, targets: Vec<Target>) -> Result<Config, Mistake> {
    let settings: Settings = toml::from_str(text).map_err(|error| Mistake {
        range: error.span().unwrap_or_default(),
        message: error.message().to_owned(),
        excerpt: Some(error.to_string()),
    })?;
    let style = style(&settings)?;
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
        style,
        limits: Limits {
            line_width: style.line_width,
            ..settings.limits.limits()
        },
        root,
        targets,
        exclude: Some(exclude),
        allowances,
    })
}

fn style(settings: &Settings) -> Result<Style, Mistake> {
    let default = Style::default();
    let indent_width = settings
        .indent_width
        .as_ref()
        .map(|width| within("indent-width", width, &Style::INDENT_WIDTHS))
        .transpose()?;
    let line_width = settings
        .line_width
        .as_ref()
        .map(|width| within("line-width", width, &Style::LINE_WIDTHS))
        .transpose()?;
    Ok(Style {
        indent_width,
        line_width: line_width.unwrap_or(default.line_width),
        ..default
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

fn globs(patterns: &[Spanned<String>]) -> Result<Gitignore, Mistake> {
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
