# xfmt

One command that formats and lints every language in a repository, built for code written by agents.

```sh
xfmt ./path
```

xfmt formats files in place and prints only the lint findings that are left. No output means the code is clean.

| Exit code | Meaning |
|---|---|
| 0 | Clean |
| 1 | Findings to fix |
| 2 | xfmt could not run, for example because of a mistake in `xfmt.toml` |

`xfmt --check` changes nothing and reports unformatted files as findings. Use it in CI.

## Install

```sh
cargo install --git ssh://git@github.com/Harville-Labs/xfmt xfmt
```

## pre-commit

Add this to `.pre-commit-config.yaml`, with `rev` set to a commit or tag:

```yaml
repos:
  - repo: https://github.com/Harville-Labs/xfmt
    rev: <commit or tag>
    hooks:
      - id: xfmt
```

The hook formats the staged files and fails the commit if it changed anything or found a problem. Stage the changes and commit again. `xfmt-check` is the same hook without the formatting.

## Exceptions

There is no comment that silences a rule. Exceptions go in `xfmt.toml` at the root of the repository, where a reviewer sees them, and each one needs a reason:

```toml
exclude = ["generated/"]

[[allow]]
rule = "comment"
paths = ["docs/examples/**"]
reason = "The examples teach through their comments."
```

Paths use `.gitignore` syntax. xfmt already skips ignored files, generated files, `migrations`, `node_modules`, `vendor` and `third_party`.
