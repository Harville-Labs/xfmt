use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const FILE: &str = ".luaurc";

/// The names that the settings of Luau's own tools declare for a folder.
#[derive(Default)]
pub(crate) struct Settings {
    /// The folder that paths start from.
    pub(crate) base: PathBuf,
    folders: HashMap<PathBuf, HashSet<String>>,
}

impl Settings {
    /// The `globals` of each `.luaurc` in the folders around a file.
    pub(super) fn globals(&mut self, file: &Path) -> &HashSet<String> {
        let folder = file.parent().unwrap_or(Path::new(""));
        let base = &self.base;
        self.folders
            .entry(folder.to_owned())
            .or_insert_with(|| read(&base.join(folder).join(".")))
    }
}

fn read(folder: &Path) -> HashSet<String> {
    let Ok(folder) = fs::canonicalize(folder) else {
        return HashSet::new();
    };
    let files = folder.ancestors().map(|folder| folder.join(FILE));
    let texts = files.filter_map(|file| fs::read_to_string(file).ok());
    texts.flat_map(|text| names(&text)).collect()
}

fn names(settings: &str) -> Vec<String> {
    let Some((_, list)) = settings.split_once("\"globals\"") else {
        return Vec::new();
    };
    let Some(list) = list.trim_start().strip_prefix(':') else {
        return Vec::new();
    };
    let list = list.split(']').next().unwrap_or_default();
    let texts = list.split('"').skip(1).step_by(2);
    texts.map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn globals_are_read_from_a_file_with_comments() {
        let text = "{\n // mode\n \"languageMode\": \"strict\",\n \"globals\": [\"a\", \"b\"],\n \"lint\": {\"*\": true}\n}";
        assert_eq!(names(text), ["a", "b"]);
        assert!(names("{\"languageMode\": \"strict\"}").is_empty());
    }
}
