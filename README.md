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

In `.svelte` and `.vue` files, xfmt formats and lints the scripts and leaves the markup and styles as they are.

## What xfmt fixes

Besides the layout, xfmt fixes these findings on its own:

- Unused imports are deleted, and the rest are sorted, in Python, TypeScript, JavaScript, Svelte and Vue.
- In Python, `f"text"` loses its `f`, and `not a in b` becomes `a not in b`.
- In TypeScript and JavaScript, a `let` that never changes becomes `const`.
- In Rust, a needless last `return` is dropped, and `a: a` in a struct becomes `a`.

xfmt reports a finding instead when the fix could change what the code does. It never deletes comments. [What xfmt fixes](docs/fix-differences.md) lists every case.

## Replacing yamllint and yamlfmt

xfmt fixes most of what yamllint's default rules report, such as indentation, brackets, blank lines and spaces before comments. It also reports:

- `duplicate-key`: a key set twice in one mapping. TOML keys and tables are checked too.
- `undefined-alias`: an alias with no anchor above it.
- `ambiguous-boolean`: `yes`, `no`, `on` or `off` as a value, which some parsers read as text.

It leaves out three yamllint defaults on purpose. A missing `---` and a `True` mean the same everywhere. A line that is still too long after formatting is usually one long string.

## Security

xfmt reports these mistakes in Python, TypeScript, JavaScript, Rust, C and C++, where they apply:

- `shell-injection`: a shell command built from a value
- `dynamic-code`: `eval`, `exec` or `new Function` on text that isn't fixed
- `sql-injection`: a value put into the text of a query
- `unsafe-load`: a loader that can run code from the file, such as `yaml.load` or `torch.load` with `weights_only=False`
- `unverified-tls`: a connection that doesn't check the certificate
- `raw-html`: a name, a message or other text put into a page as HTML
- `predictable-file`: a temporary file with a name that others can guess
- `weak-random`: a password or token made with a predictable generator
- `secret`: a key for AWS, GitHub, Anthropic, OpenAI, Slack or Stripe, or a private key

`secret` also covers YAML and TOML, and the message never shows the key. The other rules skip tests, examples and benchmarks. xfmt only reads the text of one file at a time, so it reports what is certain there and misses the rest.

## Speed

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/benchmark-dark.svg">
  <img alt="Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, yamlfmt and Prettier with yamllint, Taplo, and Tombi. The numbers are in the table below." src="docs/benchmark-light.svg">
</picture>

Every time covers linting and formatting. A formatter that doesn't lint is paired with the linter people usually run beside it. The gap is smaller the first time xfmt formats a project, because saving the files takes most of that time.

<details>
<summary>Times and method</summary>

<!-- benchmark table -->
| Language | Tool | Already formatted | xfmt is faster by | First time | xfmt is faster by |
|---|---|---|---|---|---|
| Python | **xfmt** | 35 ms (33 ms to 40 ms) |  | 123 ms (119 ms to 136 ms) |  |
| Python | Ruff 0.17.8 | 141 ms (132 ms to 149 ms) | 4.0× | 182 ms (176 ms to 211 ms) | 1.5× |
| Python | Black 26.12.0 + Flake8 7.5.0 | 6.4 s (6.4 s to 7.3 s) | 184× | 13.4 s (13.4 s to 28.0 s) | 109× |
| TypeScript and JavaScript | **xfmt** | 26 ms (25 ms to 30 ms) |  | 129 ms (121 ms to 144 ms) |  |
| TypeScript and JavaScript | oxfmt 0.84.0 + oxlint 1.99.0 | 117 ms (113 ms to 127 ms) | 4.5× | 200 ms (190 ms to 263 ms) | 1.6× |
| TypeScript and JavaScript | Biome 2.6.11 | 232 ms (219 ms to 257 ms) | 8.8× | 286 ms (271 ms to 341 ms) | 2.2× |
| TypeScript and JavaScript | Prettier 3.10.3 + ESLint 10.17.0 | 8.5 s (8.2 s to 8.7 s) | 324× | 8.8 s (8.6 s to 8.9 s) | 68× |
| Rust | **xfmt** | 12 ms (11 ms to 14 ms) |  | 26 ms (22 ms to 27 ms) |  |
| Rust | rustfmt 1.11.0 + Clippy 0.1.100 | 646 ms (633 ms to 883 ms) | 53× | 704 ms (686 ms to 735 ms) | 28× |
| TOML | **xfmt** | 21 ms (20 ms to 23 ms) |  | 99 ms (95 ms to 118 ms) |  |
| TOML | Taplo 0.9.3 | 850 ms (831 ms to 878 ms) | 40× | 1.0 s (999 ms to 1.0 s) | 10× |
| TOML | Tombi 1.12.1 | 325 ms (311 ms to 332 ms) | 15× | 369 ms (361 ms to 379 ms) | 3.7× |
| YAML | **xfmt** | 22 ms (20 ms to 27 ms) |  | 101 ms (98 ms to 133 ms) |  |
| YAML | yamlfmt 0.21.0 + yamllint 1.38.0 | 13.3 s (13.2 s to 13.6 s) | 608× | 13.6 s (13.6 s to 13.7 s) | 135× |
| YAML | Prettier 3.10.3 + yamllint 1.38.0 | 17.3 s (16.8 s to 17.6 s) | 790× | 17.5 s (17.4 s to 17.6 s) | 174× |
<!-- end of benchmark table -->

Times are medians, with the fastest and slowest run in brackets. Each tool uses its default rules and threads and no cache, and the tools take turns. Formatters use a line width of 100. Pairs run one after the other. Pairs with Black, Prettier or yamlfmt ran 3 times, and the rest 15 times. Other programs were running on the machine.

Every language uses 1,500 real files, except Rust. Clippy only lints projects that compile, so Rust uses xfmt's own source, with its dependencies already compiled.

The linters don't check the same things. Clippy checks types as well, which xfmt doesn't do.

`scripts/benchmark.py` runs the benchmark and `scripts/benchmark_chart.py` redraws the chart and this table.

</details>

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

## Editors

`xfmt --lsp` is a language server. It shows findings as you type, before you save, and formats to exactly what `xfmt` would write.

- **VS Code and Cursor**: build the extension in [editors/vscode](editors/vscode) and install the `.vsix`. It isn't in the marketplace.
- **Neovim and Helix**: add the server command to your settings, as shown in [docs/editors.md](docs/editors.md).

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

## License

[MIT](LICENSE)
