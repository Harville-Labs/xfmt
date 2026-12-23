use serde::Deserialize;
use toml::Spanned;
use xfmt_repo::DesignSettings;

use super::mistake::Mistake;

/// What a project says about its design system and its classes.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Design {
    #[serde(default)]
    components: Vec<Spanned<String>>,
    #[serde(default)]
    classes: Vec<Spanned<String>>,
}

impl Design {
    pub(super) fn read(&self) -> Result<DesignSettings, Mistake> {
        let components = self.components.iter().map(|entry| {
            let value = entry.get_ref();
            let name = value.trim_matches('/');
            let is_folder = value.contains('/') && value.starts_with(char::is_alphanumeric);
            if is_folder
                || name.is_empty()
                || value.contains(['*', '\\', ' '])
                || value.starts_with('.')
            {
                let message = "`components` takes folders from the root of the repository, such as \
                               `/src/components/ui/`, and packages, such as `@acme/ui`.";
                return Err(Mistake::at(entry, message.to_owned()));
            }
            Ok(value.clone())
        });
        let classes = self.classes.iter().map(|entry| {
            let value = entry.get_ref();
            let name = value.strip_suffix('*').unwrap_or(value);
            let is_wrong = |letter: char| letter.is_whitespace() || matches!(letter, '*' | ':');
            let is_folder = value.contains('/') && value.starts_with(char::is_alphanumeric);
            if is_folder || name.is_empty() || name.starts_with('.') || name.contains(is_wrong) {
                let message = "`classes` takes one class in each entry, without a dot or a \
                               variant, such as `prose` or `prose-*`.";
                return Err(Mistake::at(entry, message.to_owned()));
            }
            Ok(value.clone())
        });
        Ok(DesignSettings {
            components: components.collect::<Result<_, _>>()?,
            classes: classes.collect::<Result<_, _>>()?,
        })
    }
}
