use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use memchr::memmem;

/// Which Rust crates are built in more than one way, so that code can be unused in one of them.
#[derive(Default)]
pub(crate) struct Variants {
    /// The folder that paths start from.
    pub(crate) base: PathBuf,
    folders: HashMap<PathBuf, bool>,
}

impl Variants {
    /// Whether the features of the crate, or the system it is built for, change what it uses.
    pub(crate) fn are_possible(&mut self, file: &Path, source: &[u8]) -> bool {
        depends_on_build(source) || self.has_features(file.parent().unwrap_or(Path::new("")))
    }

    fn has_features(&mut self, folder: &Path) -> bool {
        if let Some(&known) = self.folders.get(folder) {
            return known;
        }
        let start = fs::canonicalize(self.base.join(folder).join("."));
        let manifest = start.ok().and_then(|start| {
            let mut manifests = start.ancestors().map(|folder| folder.join("Cargo.toml"));
            manifests.find_map(|manifest| fs::read_to_string(manifest).ok())
        });
        let has_features = manifest.is_some_and(|manifest| {
            ["[features]", "[target.", "cfg("]
                .iter()
                .any(|part| manifest.contains(part))
        });
        self.folders.insert(folder.to_owned(), has_features);
        has_features
    }
}

/// Whether a file has a `cfg` that asks for more than whether this is a test.
fn depends_on_build(source: &[u8]) -> bool {
    ["cfg(", "cfg!(", "cfg_attr("].iter().any(|start| {
        memmem::find_iter(source, start).any(|at| {
            let condition = &source[at + start.len()..];
            !condition.starts_with(b"test") && !condition.starts_with(b"not(test")
        })
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::Variants;

    #[test]
    fn a_crate_with_features_or_a_file_with_cfg_is_built_in_several_ways() {
        let folder = tempfile::tempdir().unwrap();
        for (name, manifest) in [
            ("plain", "[package]\n"),
            ("many", "[package]\n[features]\na = []\n"),
        ] {
            fs::create_dir_all(folder.path().join(name).join("src")).unwrap();
            fs::write(folder.path().join(name).join("Cargo.toml"), manifest).unwrap();
        }
        let mut variants = Variants {
            base: folder.path().to_owned(),
            ..Variants::default()
        };
        let mut check =
            |file: &str, source: &str| variants.are_possible(file.as_ref(), source.as_bytes());
        assert!(!check("plain/src/a.rs", "#[cfg(test)]\nmod tests;\n"));
        assert!(check("plain/src/a.rs", "#[cfg(unix)]\nmod b;\n"));
        assert!(check("many/src/a.rs", ""));
    }
}
