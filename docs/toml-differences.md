# Where xfmt's TOML formatting differs from Taplo's

xfmt writes what `taplo format` writes with `column_width=100` and `array_auto_collapse=false`,
apart from the cases below. That setting keeps an array on several lines when its author wrote it
that way, as xfmt does for Python. The numbers come from `scripts/oracle_config.py` on 1,883 files,
most of them generated Cargo manifests, and on 2,351 varied files from package caches and projects,
compared with Taplo 0.9.3. xfmt never sorts keys or tables and never changes a quote.

## Rows of numbers stay rows

A broken array of numbers, dates or booleans keeps the rows it has, and a long row wraps at the
page width. Taplo gives every number its own line.

```toml
matrix = [
  1, 0, 0,
  0, 1, 0,
]
```

Reason: a grid reads as a grid, and a table of 4,000 numbers should not take 4,000 lines.

## `=` signs lined up on purpose stay lined up

When every `=` in a run of neighbouring lines is in the same column, and at least one has two
spaces in front of it, xfmt keeps them lined up at the smallest width that fits. Taplo removes the
extra spaces. Once one line is out of place, xfmt removes them too.

```toml
max_width     = 160
wrap_comments = true
```

## Only neighbouring comments line up

Taplo lines up the comments in a whole run of entries, as far right as its longest line, even if
that line has no comment. xfmt lines up comments on lines next to each other, and only if they
still fit on the page.

Taplo:

```toml
a = 2                              # why
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa = 1
```

xfmt:

```toml
a = 2 # why
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa = 1
```

## A long comment does not break the value before it

Taplo breaks an array when the comment after it is too long. xfmt leaves the array on its line,
because breaking it does not shorten the comment.

## Extra blank lines and spaces go

xfmt removes blank lines at the start of a file, at both ends of an array, and between the brackets
of an empty array. It also removes spaces at the end of a comment. Taplo keeps them.

## What xfmt never rewrites

- files encrypted with SOPS: a top-level `sops` table, or a value that starts with
  `ENC[AES256_GCM`. These are not linted either.
- lockfiles: `pylock.toml`, `pylock.*.toml`, and names ending in `-lock.toml` or `.lock.toml`
- anything it cannot read, such as a syntax error, an inline table over several lines, which TOML
  1.0 does not allow, or two comments between an array item and its comma. xfmt says where and why.
