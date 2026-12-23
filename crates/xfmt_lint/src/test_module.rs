use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

const MAX_LEVELS: usize = 8;
const LONGEST_MODULE: u64 = 1_000_000;

/// Which Rust files are only compiled for tests, because the module that names them says so.
#[derive(Default)]
pub(crate) struct TestModules {
    /// The folder that paths start from.
    pub(crate) base: PathBuf,
    files: HashMap<PathBuf, bool>,
}

impl TestModules {
    pub(crate) fn contain(&mut self, file: &Path) -> bool {
        self.is_for_tests(&self.base.join(file), 0)
    }

    fn is_for_tests(&mut self, file: &Path, level: usize) -> bool {
        if let Some(&known) = self.files.get(file) {
            return known;
        }
        let is_known = level < MAX_LEVELS
            && declaring_files(file).is_some_and(|(name, parents)| {
                parents.iter().any(|parent| {
                    declares_test_module(parent, &name) || self.is_for_tests(parent, level + 1)
                })
            });
        self.files.insert(file.to_owned(), is_known);
        is_known
    }
}

/// The name of a file's module, and the files that exist and could declare it.
fn declaring_files(file: &Path) -> Option<(String, Vec<PathBuf>)> {
    let stem = file.file_stem()?.to_str()?;
    let folder = file.parent()?;
    let (name, folder) = match stem {
        "lib" | "main" => return None,
        "mod" => (folder.file_name()?.to_str()?, folder.parent()?),
        _ => (stem, folder),
    };
    let beside = ["mod.rs", "lib.rs", "main.rs"].map(|name| folder.join(name));
    let above = folder.with_extension("rs");
    let parents = beside.into_iter().chain([above]);
    let parents = parents.filter(|parent| parent != file && is_readable(parent));
    Some((name.to_owned(), parents.collect()))
}

fn is_readable(file: &Path) -> bool {
    fs::metadata(file).is_ok_and(|found| found.is_file() && found.len() < LONGEST_MODULE)
}

/// Whether the file has `#[cfg(test)] mod name;`, perhaps with other attributes in between.
fn declares_test_module(file: &Path, name: &str) -> bool {
    let Ok(source) = fs::read_to_string(file) else {
        return false;
    };
    let declaration = format!("mod {name};");
    memchr::memmem::find_iter(source.as_bytes(), &declaration).any(|at| {
        let before = source[..at].rsplit([';', '}']).next().unwrap_or_default();
        ["test)", "all(test", "any(test"]
            .iter()
            .any(|test| before.contains(&format!("#[cfg({test}")))
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::TestModules;

    #[test]
    fn a_module_is_for_tests_if_a_module_above_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let file = folder.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, text).unwrap();
            file
        };
        write("lib.rs", "mod a;\n#[cfg(test)]\nmod b;\nmod c;\n");
        let plain = write("a.rs", "");
        let marked = write("b.rs", "mod d;\n");
        let below = write("b/d.rs", "");
        write(
            "c/mod.rs",
            "#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod e;\n",
        );
        let nested = write("c/e.rs", "");
        let mut modules = TestModules::default();
        assert!(!modules.contain(&plain));
        assert!(modules.contain(&marked));
        assert!(modules.contain(&below));
        assert!(modules.contain(&nested));
    }
}
