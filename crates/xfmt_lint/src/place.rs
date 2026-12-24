use std::path::Path;

const TEST_SUPPORT: &[&str] = &[
    "benches",
    "benchmarks",
    "examples",
    "fixtures",
    "spec",
    "test-fixtures",
    "testdata",
    "testing",
    "testsuite",
];

#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub(crate) owns_environment: bool,
    pub(crate) prints_output: bool,
    /// Tests and what they use, such as fixtures and benchmarks.
    pub(crate) holds_test_code: bool,
}

impl Place {
    pub(crate) fn of(path: &Path) -> Self {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let stem = name.split('.').next().unwrap_or_default();
        let is_within = |folders: &[&str]| {
            path.parent().is_some_and(|parent| {
                parent
                    .components()
                    .filter_map(|part| part.as_os_str().to_str())
                    .any(|part| folders.contains(&part))
            })
        };
        let is_script =
            is_within(&["scripts", "bin", "cmd", "cli"]) || matches!(stem, "main" | "cli");
        let is_test = is_within(&["test", "tests", "e2e", "__tests__"])
            || name.contains(".test.")
            || name.contains(".spec.")
            || name.starts_with("test_")
            || stem.ends_with("_test")
            || stem == "conftest";
        let is_settings = matches!(stem, "config" | "settings" | "env" | "environment")
            || name.contains(".config.")
            || is_within(&["config", "env"]);
        Self {
            owns_environment: is_settings || is_script || is_test || name == "build.rs",
            prints_output: is_script,
            holds_test_code: is_test || is_within(TEST_SUPPORT),
        }
    }
}
