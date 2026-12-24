//! Which settings make a checker stricter, and which make it look away.

use std::path::Path;

/// What a change of a setting means.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Meaning {
    /// `true` checks more. Without the setting, the value is this one.
    On(bool),
    /// `false` checks more.
    Off,
    /// Each entry is an exception.
    Exceptions,
    /// The key itself is an exception, and its value says why.
    Exception,
    /// The same, but the last key is a file, which can get another name.
    ExceptionsOfFile,
    /// Each entry is something that gets checked.
    Demands,
    /// Each entry is an exception, and without the list nothing is checked.
    Fence,
    /// A higher number lets more through. Without the setting, the limit is this one.
    AtMost(Option<f64>),
    /// A lower number lets more through.
    AtLeast,
    /// These values, from the loosest, and the place of a missing one among them.
    Levels(&'static [&'static str], usize),
    /// The name of something that checks.
    Name,
}

use Meaning::{
    AtLeast, AtMost, Demands, Exception, Exceptions, ExceptionsOfFile, Fence, Levels, Name, Off, On,
};

/// A setting by its keys with `/` in between. `*` stands for any part of a key.
pub(super) type Setting = (&'static str, Meaning);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Notation {
    Json,
    Toml,
}

/// The settings of one tool, or of several in one file.
pub(super) struct Kind {
    pub(super) notation: Notation,
    pub(super) settings: &'static [Setting],
    /// A setting that turns on all others which are `On`, unless they say otherwise.
    pub(super) strict: &'static [&'static str],
}

const LINTS: Meaning = Levels(&["allow", "", "warn", "deny", "forbid"], 1);
const RULES: Meaning = Levels(&["ignore", "", "warn", "error"], 1);
const REPORTS: Meaning = Levels(
    &[
        "none",
        "false",
        "",
        "information",
        "warning",
        "error",
        "true",
    ],
    2,
);
const BIOME: Meaning = Levels(&["off", "", "info", "warn", "error", "on"], 1);
const PYRIGHT: Meaning = Levels(
    &["off", "basic", "standard", "strict", "recommended", "all"],
    2,
);

const XFMT: &[Setting] = &[
    ("allow/*/paths", Exceptions),
    ("exclude", Exceptions),
    ("used-elsewhere", Exceptions),
    ("provided-packages", Exceptions),
    ("limits/component-lines", AtMost(None)),
    ("limits/file-lines", AtMost(Some(500.0))),
    ("limits/nesting", AtMost(Some(4.0))),
    ("limits/function-lines", AtMost(Some(100.0))),
    ("limits/parameters", AtMost(Some(7.0))),
    ("override/*/limits/component-lines", AtMost(None)),
    ("override/*/limits/file-lines", AtMost(Some(500.0))),
    ("override/*/limits/nesting", AtMost(Some(4.0))),
    ("override/*/limits/function-lines", AtMost(Some(100.0))),
    ("override/*/limits/parameters", AtMost(Some(7.0))),
    ("language/*/allow/*", Exception),
    ("language/*/limits/component-lines", AtMost(None)),
    ("language/*/limits/file-lines", AtMost(Some(500.0))),
    ("language/*/limits/nesting", AtMost(Some(4.0))),
    ("language/*/limits/function-lines", AtMost(Some(100.0))),
    ("language/*/limits/parameters", AtMost(Some(7.0))),
    ("pin-by-hash", On(false)),
    ("no-import-cycles", On(false)),
    ("require-types", On(false)),
    ("no-weakened-checks", On(false)),
    ("safety-comments", Off),
    ("check/*/name", Name),
    ("check/*/paths", Demands),
    ("check/*/forbid", Demands),
    ("check/*/forbid-import", Demands),
    ("layer/*/name", Name),
    ("layer/*/paths", Demands),
    ("layer/*/never-import", Demands),
    ("layer/*/owns", Demands),
    ("layer/*/may-import", Fence),
];

const TYPESCRIPT: &[Setting] = &[
    ("compilerOptions/strict", On(false)),
    ("compilerOptions/alwaysStrict", On(false)),
    ("compilerOptions/noImplicitAny", On(false)),
    ("compilerOptions/noImplicitThis", On(false)),
    ("compilerOptions/strictBindCallApply", On(false)),
    ("compilerOptions/strictFunctionTypes", On(false)),
    ("compilerOptions/strictNullChecks", On(false)),
    ("compilerOptions/strictPropertyInitialization", On(false)),
    ("compilerOptions/useUnknownInCatchVariables", On(false)),
    ("compilerOptions/checkJs", On(false)),
    ("compilerOptions/exactOptionalPropertyTypes", On(false)),
    ("compilerOptions/noFallthroughCasesInSwitch", On(false)),
    ("compilerOptions/noImplicitOverride", On(false)),
    ("compilerOptions/noImplicitReturns", On(false)),
    ("compilerOptions/noUncheckedIndexedAccess", On(false)),
    ("compilerOptions/noUnusedLocals", On(false)),
    ("compilerOptions/noUnusedParameters", On(false)),
    ("compilerOptions/skipLibCheck", Off),
    ("exclude", Exceptions),
];
const TYPESCRIPT_STRICT: &[&str] = &[
    "compilerOptions/alwaysStrict",
    "compilerOptions/noImplicitAny",
    "compilerOptions/noImplicitThis",
    "compilerOptions/strictBindCallApply",
    "compilerOptions/strictFunctionTypes",
    "compilerOptions/strictNullChecks",
    "compilerOptions/strictPropertyInitialization",
    "compilerOptions/useUnknownInCatchVariables",
];

const PYPROJECT: &[Setting] = &[
    ("tool/mypy/strict", On(false)),
    ("tool/mypy/check_untyped_defs", On(false)),
    ("tool/mypy/disallow_any_generics", On(false)),
    ("tool/mypy/disallow_incomplete_defs", On(false)),
    ("tool/mypy/disallow_untyped_calls", On(false)),
    ("tool/mypy/disallow_untyped_defs", On(false)),
    ("tool/mypy/no_implicit_reexport", On(false)),
    ("tool/mypy/warn_return_any", On(false)),
    ("tool/mypy/warn_unused_ignores", On(false)),
    ("tool/mypy/ignore_errors", Off),
    ("tool/mypy/ignore_missing_imports", Off),
    ("tool/mypy/disable_error_code", Exceptions),
    ("tool/mypy/enable_error_code", Demands),
    ("tool/mypy/exclude", Exceptions),
    ("tool/mypy/overrides/*/ignore_errors", Off),
    ("tool/mypy/overrides/*/disable_error_code", Exceptions),
    ("tool/pyright/typeCheckingMode", PYRIGHT),
    ("tool/pyright/report*", REPORTS),
    ("tool/pyright/ignore", Exceptions),
    ("tool/pyright/exclude", Exceptions),
    ("tool/pyright/strict", Demands),
    ("tool/ty/rules/*", RULES),
    ("tool/ty/src/exclude", Exceptions),
    ("tool/ruff/lint/ignore", Exceptions),
    ("tool/ruff/lint/extend-ignore", Exceptions),
    ("tool/ruff/lint/select", Demands),
    ("tool/ruff/lint/extend-select", Demands),
    ("tool/ruff/lint/per-file-ignores/*", ExceptionsOfFile),
    ("tool/ruff/lint/mccabe/max-complexity", AtMost(None)),
    ("tool/coverage/report/fail_under", AtLeast),
    ("tool/coverage/report/omit", Exceptions),
    ("tool/coverage/run/omit", Exceptions),
];

const RUFF: &[Setting] = &[
    ("lint/ignore", Exceptions),
    ("lint/extend-ignore", Exceptions),
    ("lint/select", Demands),
    ("lint/extend-select", Demands),
    ("lint/per-file-ignores/*", ExceptionsOfFile),
    ("lint/mccabe/max-complexity", AtMost(None)),
];

const PYRIGHT_FILE: &[Setting] = &[
    ("typeCheckingMode", PYRIGHT),
    ("report*", REPORTS),
    ("ignore", Exceptions),
    ("exclude", Exceptions),
    ("strict", Demands),
];

const TY: &[Setting] = &[("rules/*", RULES), ("src/exclude", Exceptions)];

const CARGO: &[Setting] = &[("lints/*/*", LINTS), ("workspace/lints/*/*", LINTS)];

const CLIPPY: &[Setting] = &[("*-threshold", AtMost(None))];

const BIOME_FILE: &[Setting] = &[
    ("linter/enabled", On(true)),
    ("linter/rules/recommended", On(true)),
    ("linter/rules/*/*", BIOME),
];

/// The settings in a file, by its name.
pub(super) fn kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_str()?;
    let is_typescript = (name.starts_with("tsconfig") || name.starts_with("jsconfig"))
        && path
            .extension()
            .is_some_and(|extension| extension == "json");
    let (notation, settings) = match name {
        _ if path == Path::new(crate::config::FILE_NAME) => (Notation::Toml, XFMT),
        _ if is_typescript => (Notation::Json, TYPESCRIPT),
        "pyproject.toml" => (Notation::Toml, PYPROJECT),
        "ruff.toml" | ".ruff.toml" => (Notation::Toml, RUFF),
        "ty.toml" => (Notation::Toml, TY),
        "pyrightconfig.json" => (Notation::Json, PYRIGHT_FILE),
        "Cargo.toml" => (Notation::Toml, CARGO),
        "clippy.toml" | ".clippy.toml" => (Notation::Toml, CLIPPY),
        "biome.json" | "biome.jsonc" => (Notation::Json, BIOME_FILE),
        _ => return None,
    };
    let strict = if is_typescript {
        TYPESCRIPT_STRICT
    } else {
        &[]
    };
    Some(Kind {
        notation,
        settings,
        strict,
    })
}
