# Configuration

xfmt works without any. Every rule is on, and the layout has no options.

What you can change goes in `xfmt.toml` at the root of the repository. xfmt uses the nearest one above the files, and a mistake in it stops the run before any file changes.

```toml
exclude = ["generated/", "vendor/**/*.css"]
line-endings = "lf"
safety-comments = true

[limits]
file-lines = 800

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

## Limits

| Key in `[limits]` | Default | Rule |
|---|---|---|
| `file-lines` | 500 | `file-length` |
| `nesting` | 4 | `nesting` |
| `function-lines` | 100 | `function-length` |
| `parameters` | 7 | `parameter-count` |

`function-lines` counts the lines that start a statement. Blank lines, comments, the entries of a list, the arguments of a call and markup don't count, and a function with its own name doesn't count towards the one around it.

`parameters` leaves out `self`. In Python it also leaves out parameters that have a default or can only be passed by name, and functions that a framework calls, such as those below `@app.command()`.

## Line endings

`line-endings` is `"lf"` or `"crlf"`. Without it, xfmt counts the files of the project and gives every file the ending that most of them have. A tie means LF.

- Shell scripts and Go always get LF. A carriage return breaks a script, and gofmt writes nothing else.
- In languages where a line break inside a string reaches the program, such as SQL, a file with such a string keeps its endings.
- In an editor, a file keeps the endings it has. The next run changes them.

Set it in a large repository. Otherwise a run on a few files, such as a commit hook, has to count the whole project first.

## Keep safety comments

The `comment` rule reports `// SAFETY:` comments like any other. With `safety-comments = true`, they may stay directly above `unsafe` Rust code. Anywhere else, they are still reported.

## What you can't change

| Fixed | Value |
|---|---|
| Line width | 100 |
| Indentation | 4 spaces in Python, Rust, C and C++, and 2 in the rest |

The [layout pages](python-differences.md) show where the result differs from the formatter you use now.
