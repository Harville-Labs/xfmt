//! What frameworks and tools find by its name, without an import.

use crate::tree::name;

/// Names that a framework looks for in a module.
const CALLED: &[&str] = &[
    "Handler",
    "activate",
    "application",
    "deactivate",
    "do_run_migrations",
    "downgrade",
    "handler",
    "lambda_handler",
    "load_tests",
    "main",
    "register",
    "setup",
    "setup_module",
    "teardown",
    "teardown_module",
    "upgrade",
];
/// Files whose exports a framework or a tool reads.
const ENTRIES: &[&str] = &[
    "default",
    "env",
    "error",
    "global-error",
    "globals",
    "hooks",
    "icon",
    "instrumentation",
    "instrumentation-client",
    "layout",
    "loading",
    "manifest",
    "middleware",
    "not-found",
    "opengraph-image",
    "page",
    "proxy",
    "robots",
    "route",
    "service-worker",
    "sitemap",
    "template",
    "_app",
    "_document",
];
const ENTRY_PARTS: &[&str] = &[
    ".config.",
    ".stories.",
    ".story.",
    ".setup.",
    ".remote.",
    ".workflow.",
];
/// Folders in which every file is found by its place.
const ENTRY_FOLDERS: &[&str] = &[
    "/pages/",
    "/routes/",
    "/api/",
    "/.storybook/",
    "/functions/",
    "/params/",
];
const SETTINGS: &[&str] = &["settings", "config", "conf", "constants_generated"];

pub(crate) fn is_called_by_framework(name: &str) -> bool {
    let is_hook = name.starts_with('_') && name.ends_with('_');
    is_hook || CALLED.contains(&name) || name.starts_with("Test")
}

/// Whether a framework or a tool starts at this file.
pub(crate) fn is_entry(path: &str) -> bool {
    let name = name(path);
    let stem = name.split('.').next().unwrap_or_default();
    name.starts_with('+')
        || ENTRIES.contains(&stem)
        || ENTRY_PARTS.iter().any(|part| name.contains(part))
        || (is_script(name) && ENTRY_FOLDERS.iter().any(|folder| path.contains(folder)))
}

/// Whether the constants of a Python file are options that a tool reads by their names.
pub(crate) fn is_settings(path: &str) -> bool {
    let stem = name(path).split('.').next().unwrap_or_default();
    SETTINGS.contains(&stem) || path.contains("/settings/") || stem.ends_with("_settings")
}

fn is_script(name: &str) -> bool {
    !name.ends_with(".py")
}

pub(crate) fn is_test(path: &str) -> bool {
    let name = name(path);
    name.contains(".test.")
        || name.contains(".spec.")
        || name.contains(".e2e.")
        || ["/test/", "/tests/", "/__tests__/", "/__mocks__/", "/e2e/"]
            .iter()
            .any(|folder| path.contains(folder))
}
