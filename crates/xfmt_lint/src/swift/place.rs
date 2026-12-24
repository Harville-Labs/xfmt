use std::path::Path;

/// Parts of the names of folders that hold tests, or code that only shows something.
const SUPPORT: &[&str] = &[
    "tests",
    "test",
    "testing",
    "testsupport",
    "testhelpers",
    "testutils",
    "mocks",
    "benchmark",
    "benchmarks",
    "example",
    "examples",
    "sample",
    "samples",
    "snippets",
    "demo",
    "fixtures",
    "playgrounds",
];

/// What the path and the imports of a file say about the code in it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Place {
    /// It holds tests, or helps them, or shows how to use a library.
    pub(super) holds_test_code: bool,
    pub(super) owns_environment: bool,
    pub(super) prints_output: bool,
}

impl Place {
    pub(super) fn of(path: &Path, source: &str) -> Self {
        let general = crate::place::Place::of(path);
        let stem = path.file_stem().and_then(|stem| stem.to_str());
        let stem = stem.unwrap_or_default();
        let is_support = |part: &str| {
            let lower = part.to_ascii_lowercase();
            SUPPORT.contains(&lower.as_str())
                || part.ends_with("Tests")
                || part.ends_with("Test")
                || part.ends_with("TestSupport")
                || part.ends_with("TestUtils")
                || part.ends_with("Benchmarks")
                || part.ends_with(".playground")
        };
        let folders = path.parent().into_iter().flat_map(Path::components);
        let imports_tests = ["import XCTest", "import Testing", "import Nimble"]
            .iter()
            .any(|import| memchr::memmem::find(source.as_bytes(), import.as_bytes()).is_some());
        let holds_test_code = general.holds_test_code
            || imports_tests
            || is_support(stem)
            || folders
                .filter_map(|part| part.as_os_str().to_str())
                .any(is_support);
        let lower = stem.to_ascii_lowercase();
        let names_settings = ["config", "environment", "settings"]
            .iter()
            .any(|part| lower.contains(part));
        Self {
            holds_test_code,
            owns_environment: general.owns_environment || names_settings || holds_test_code,
            prints_output: general.prints_output || holds_test_code,
        }
    }
}
