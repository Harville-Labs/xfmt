use xfmt_format::go::{Id, Node};

use super::{Call, Check};
use crate::Rule;

const EXTRACT: &str = "The archive chooses this name, so `../../.ssh/authorized_keys` writes outside the folder. Open the folder with `os.OpenRoot` and create the files through it, or check the name with `filepath.IsLocal`.";

/// Parts of code that keeps the names of an archive inside a folder.
const GUARDS: &[&str] = &[
    "IsLocal",
    "Localize",
    "HasPrefix",
    "filepath.Rel",
    "OpenRoot",
    "OpenInRoot",
    "SecureJoin",
    "\"..\"",
    "\"../\"",
    "valid",
    "Valid",
    "sanit",
    "Sanit",
    "safe",
    "Safe",
];

impl Check<'_> {
    /// Reports `filepath.Join(folder, header.Name)` for an entry of a tar or zip archive.
    pub(super) fn check_entry_path(&mut self, id: Id, call: &Call) {
        let takes_path = matches!(
            (call.package, call.name),
            ("path/filepath" | "path", "Join")
                | (
                    "os",
                    "Create" | "OpenFile" | "WriteFile" | "Mkdir" | "MkdirAll"
                )
        );
        if !takes_path || self.place.holds_test_code {
            return;
        }
        let reads_archive = ["archive/tar", "archive/zip"]
            .iter()
            .any(|path| self.names.imports(path));
        let is_entry = reads_archive
            && call
                .arguments
                .iter()
                .any(|&value| self.is_entry_name(value));
        let source = self.function_source;
        let is_checked = || GUARDS.iter().any(|guard| source.contains(guard));
        if is_entry && !*self.checks_entries.get_or_init(is_checked) {
            self.report(Rule::UnsafeExtract, id, EXTRACT);
        }
    }

    /// Whether this is the name of an entry, also after `filepath.Clean`, which keeps a leading
    /// `../`.
    fn is_entry_name(&self, value: Id) -> bool {
        let mut value = value;
        if let Some(&set) = self.name(value).and_then(|name| self.values.get(name)) {
            value = set;
        }
        if let Some(call) = self.call(value)
            && call.package == "path/filepath"
            && matches!(call.name, "Clean" | "FromSlash")
            && let &[inner] = call.arguments
        {
            value = inner;
        }
        let Node::Selector { target, name } = self.tree().node(value) else {
            return false;
        };
        self.text(name) == "Name" && self.name(target).is_some_and(|name| self.is_entry(name))
    }

    /// Whether a name holds an entry: from `reader.Next()`, `range reader.File`, or a parameter.
    fn is_entry(&self, name: &str) -> bool {
        let holds = [format!("{name} *tar.Header"), format!("{name} *zip.File")];
        holds.iter().any(|text| self.source.contains(text))
            || self.function_source.lines().any(|line| {
                let line = line.trim();
                let from_tar =
                    line.contains(".Next()") && line.trim_start_matches("if ").starts_with(name);
                let from_zip =
                    line.contains(&format!(", {name} := range ")) && line.contains(".File");
                from_tar || from_zip
            })
    }
}
