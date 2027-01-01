use super::check;
use crate::guard::Change;

fn weakened(path: &str, old: &str, new: &str) -> Vec<String> {
    let change = Change {
        path: path.into(),
        old: Some(old.into()),
        new: Some(new.into()),
    };
    let found = check(&change, &[]).into_iter();
    let found = found.map(|weakening| {
        let spot = weakening.spot;
        format!("{}:{} {}", spot.line, spot.column, weakening.message)
    });
    found.collect()
}

/// Each case is a file, its stricter text, its looser text, and what the change to that says.
fn check_both_ways(cases: &[(&str, &str, &str, &str)]) {
    for (path, strict, loose, expected) in cases {
        assert_eq!(weakened(path, strict, loose), [*expected], "{path} {loose}");
        assert_eq!(weakened(path, loose, strict), [""; 0], "{path} {strict}");
    }
}

#[test]
fn looser_settings_of_xfmt_are_found() {
    check_both_ways(&[
        (
            "xfmt.toml",
            "[language.python]\nline-width = 88\n",
            "[language.python]\nallow = { comment = \"why\" }\n",
            "2:11 `language.python.allow.comment` is a new exception.",
        ),
        (
            "xfmt.toml",
            "limits = { nesting = 3 }\n",
            "limits = { nesting = 3 }\nlanguage.go.limits.nesting = 5\n",
            "2:20 `language.go.limits.nesting` went from 3 to 5.",
        ),
        (
            "xfmt.toml",
            "",
            "[[allow]]\nrule = \"nesting\"\npaths = [\"/old/\"]\n",
            "3:1 `allow.nesting.paths` now has `/old/`.",
        ),
        (
            "xfmt.toml",
            "exclude = [\"a\"]\n",
            "exclude = [\"a\", \"b\"]\n",
            "1:1 `exclude` now has `b`.",
        ),
        (
            "xfmt.toml",
            "",
            "[limits]\nfile-lines = 900\n",
            "2:1 `limits.file-lines` went from 500 to 900.",
        ),
        (
            "xfmt.toml",
            "pin-by-hash = true\n",
            "",
            "1:1 `pin-by-hash` is no longer on.",
        ),
        (
            "xfmt.toml",
            "[[check]]\nname = \"no-eval\"\nmessage = \"x\"\npaths = [\"a\"]\nforbid = [\"eval\"]\n",
            "",
            "1:1 The check `no-eval` is gone.",
        ),
    ]);
}

#[test]
fn looser_settings_of_type_checkers_and_linters_are_found() {
    check_both_ways(&[
        (
            "web/tsconfig.json",
            "{\n  // Strict.\n  \"compilerOptions\": { \"strict\": true, },\n}\n",
            "{\n  \"compilerOptions\": { \"strict\": true, \"noImplicitAny\": false }\n}\n",
            "2:41 `compilerOptions.noImplicitAny` is no longer on.",
        ),
        (
            "pyproject.toml",
            "[tool.mypy]\nstrict = true\n",
            "[tool.mypy]\nstrict = false\n",
            "2:1 `tool.mypy.strict` is no longer on.",
        ),
        (
            "pyproject.toml",
            "[tool.coverage.report]\nfail_under = 90\n",
            "[tool.coverage.report]\nfail_under = 80\n",
            "2:1 `tool.coverage.report.fail_under` went from 90 to 80.",
        ),
        (
            "pyproject.toml",
            "[tool.ruff.lint.per-file-ignores]\n",
            "[tool.ruff.lint.per-file-ignores]\n\"docs/b.py\" = [\"B006\"]\n",
            "2:2 `tool.ruff.lint.per-file-ignores.docs/b.py` now has `B006`.",
        ),
        (
            "ty.toml",
            "[rules]\nunresolved-import = \"error\"\n",
            "[rules]\nunresolved-import = \"ignore\"\n",
            "2:1 `rules.unresolved-import` is only `ignore` now.",
        ),
        (
            "Cargo.toml",
            "[lints.clippy]\nunwrap_used = \"deny\"\n",
            "[lints.clippy]\nunwrap_used = { level = \"allow\" }\n",
            "2:1 `lints.clippy.unwrap_used` is only `allow` now.",
        ),
        (
            "biome.json",
            "{ \"linter\": { \"enabled\": true } }\n",
            "{ \"linter\": { \"enabled\": false } }\n",
            "1:16 `linter.enabled` is no longer on.",
        ),
    ]);
}

#[test]
fn settings_that_only_moved_are_silent() {
    for (path, old, new) in [
        (
            "pyproject.toml",
            "[tool.ruff.lint.per-file-ignores]\n\"docs/a.py\" = [\"B006\"]\n",
            "[tool.ruff.lint.per-file-ignores]\n\"docs/b.py\" = [\"B006\"]\n",
        ),
        (
            "pyproject.toml",
            "[tool.ruff]\nignore = [\"E501\"]\n",
            "[tool.ruff.lint]\nignore = [\"E501\"]\n",
        ),
        (
            "tsconfig.json",
            "{ \"compilerOptions\": { \"strict\": true } }",
            "{ \"extends\": \"@tsconfig/strictest\" }",
        ),
        (
            "tsconfig.json",
            "{ \"compilerOptions\": { \"noImplicitAny\": true } }",
            "{ \"compilerOptions\": { \"strict\": true } }",
        ),
        (
            "xfmt.toml",
            "exclude = [\"a\", \"b\"]\n",
            "exclude = [\"b\", \"a\"]\n",
        ),
        ("pyproject.toml", "[tool.mypy]\nstrict = true\n", "[tool"),
    ] {
        assert_eq!(weakened(path, old, new), [""; 0], "{path} {new}");
    }
}
