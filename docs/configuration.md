# Configuration

xfmt works without any. The layout has no options, and every rule is on.

What you can change goes in `xfmt.toml` at the root of the repository. xfmt uses the nearest one above the files, and a mistake in it stops the run before any file changes.

```toml
exclude = ["generated/", "*.min.css"]
safety-comments = true

[[allow]]
rule = "comment"
paths = ["docs/examples/**"]
reason = "The examples teach through their comments."
```

## Exclude files

`exclude` lists files that xfmt neither formats nor lints, in `.gitignore` syntax. It already [leaves many files alone](command-line.md#files-xfmt-leaves-alone).

## Allow a rule

Each `[[allow]]` turns off one rule for some paths, along with its automatic fix. All three keys are required. The paths use `.gitignore` syntax too.

To turn a rule off everywhere, allow it for all paths:

```toml
[[allow]]
rule = "file-length"
paths = ["**"]
reason = "We split files by feature, not by size."
```

There is no comment that silences a rule on one line, because an agent would use it. An exception is made where a reviewer sees it.

## Keep safety comments

The `comment` rule reports `// SAFETY:` comments like any other. With `safety-comments = true`, they may stay directly above `unsafe` Rust code. Anywhere else, they are still reported.

## What you can't change

| Fixed | Value |
|---|---|
| Line width | 100 |
| Lines in a file | 500 |
| Levels of nesting in a function | 4 |
| Indentation | 4 spaces in Python, Rust, C and C++, and 2 in the rest |

The [layout pages](python-differences.md) show where the result differs from the formatter you use now.
