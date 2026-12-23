use serde::Deserialize;
use toml::{Spanned, Value};

use super::mistake::Mistake;

const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/tag/v");

/// The part of an `xfmt.toml` that every version reads, whatever else is in it.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Pinned {
    required_version: Option<Spanned<Value>>,
}

/// Fails if the settings ask for another version of xfmt than this one.
pub(crate) fn check(text: &str) -> Result<(), Mistake> {
    let pinned = toml::from_str(text).map_err(Mistake::from)?;
    let Pinned {
        required_version: Some(required),
    } = pinned
    else {
        return Ok(());
    };
    let own = env!("CARGO_PKG_VERSION");
    let message = match required.get_ref().as_str() {
        Some(version) if version == own => return Ok(()),
        Some(version) if is_exact(version) => format!(
            "This repository needs xfmt {version}, and this is {own}. Get it from \
             {RELEASES}{version}. GitHub Actions and pre-commit take the tag `v{version}`."
        ),
        _ => format!("`required-version` has to be one exact version, such as \"{own}\"."),
    };
    Err(Mistake::at(&required, message))
}

fn is_exact(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut numbers = core.split('.');
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    numbers.clone().count() == 3 && numbers.all(is_number) && !version.contains(char::is_whitespace)
}
