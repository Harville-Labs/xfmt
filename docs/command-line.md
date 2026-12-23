# Command line

```sh
xfmt [--check] [--safety-comments] [PATHS]...
```

`PATHS` are files or folders. Without any, xfmt takes the current folder.

| Option | What it does |
|---|---|
| `--check` | Changes nothing, and reports unformatted files as findings. Use it in CI. |
| `--safety-comments` | Keeps `// SAFETY:` comments above `unsafe` Rust code. [The setting](configuration.md#keep-safety-comments) also reaches editors. |
| `--lsp` | Serves an [editor](editors.md). |
| `--licenses` | Prints the licenses of xfmt and of gofmt, which the Go formatter follows. |
| `--version` | Prints the version. |

## Exit codes

| Exit code | Meaning |
|---|---|
| 0 | Clean |
| 1 | Findings to fix |
| 2 | xfmt could not run, for example because of a mistake in `xfmt.toml` |

A run that formats files but finds nothing else exits with 0. With `--check`, an unformatted file is a finding.

## Output

Each finding is one line on standard output:

```text
path:line:column rule: What is wrong, and how to fix it.
```

Errors about xfmt itself go to standard error. The order of the findings is the same in every run.

## Files xfmt leaves alone

- Files that `.gitignore` or `.ignore` excludes, and what `xfmt.toml` excludes.
- Everything in folders called `migrations`, `node_modules`, `vendor` or `third_party`.
- Generated files, known by their name (`.gen.`, `.generated.`, `_pb2.`, `.pb.`) or by a header such as `DO NOT EDIT`.
- Lockfiles, and YAML, TOML and JSON files encrypted with SOPS.
- [Minified CSS](css-differences.md#what-xfmt-never-rewrites), and [JSON files over 1 MB](json-differences.md#what-xfmt-never-rewrites).

This also holds for files that you name one by one, as pre-commit does.
