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
- In TypeScript and JavaScript, a `let` that never changes becomes `const`, and `catch (e)` loses an `e` that nothing reads.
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
  <img alt="Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, clang-format with clang-tidy, yamlfmt and Prettier with yamllint, Taplo, and Tombi. The numbers are in the table below." src="docs/benchmark-light.svg">
</picture>

Every time covers linting and formatting. A formatter that doesn't lint is paired with the linter people usually run beside it. The gap is smaller the first time xfmt formats a project, because saving the files takes most of that time.

<details>
<summary>Times and method</summary>

<!-- benchmark table -->
| Language | Tool | Already formatted | xfmt is faster by | First time | xfmt is faster by |
|---|---|---|---|---|---|
| Python | **xfmt** | 37 ms (35 ms to 38 ms) |  | 141 ms (138 ms to 147 ms) |  |
| Python | Ruff 0.17.8 | 129 ms (124 ms to 132 ms) | 3.5× | 253 ms (247 ms to 261 ms) | 1.8× |
| Python | Black 26.12.0 + Flake8 7.5.0 | 6.1 s (5.9 s to 6.1 s) | 165× | 12.4 s (11.7 s to 12.7 s) | 88× |
| TypeScript and JavaScript | **xfmt** | 27 ms (25 ms to 36 ms) |  | 123 ms (119 ms to 142 ms) |  |
| TypeScript and JavaScript | oxfmt 0.84.0 + oxlint 1.99.0 | 119 ms (113 ms to 140 ms) | 4.5× | 195 ms (190 ms to 214 ms) | 1.6× |
| TypeScript and JavaScript | Biome 2.6.11 | 229 ms (213 ms to 288 ms) | 8.6× | 282 ms (267 ms to 378 ms) | 2.3× |
| TypeScript and JavaScript | Prettier 3.10.3 + ESLint 10.17.0 | 8.2 s (8.0 s to 8.3 s) | 305× | 9.0 s (8.4 s to 9.5 s) | 74× |
| Rust | **xfmt** | 14 ms (12 ms to 19 ms) |  | 35 ms (33 ms to 37 ms) |  |
| Rust | rustfmt 1.11.0 + Clippy 0.1.100 | 940 ms (929 ms to 1.0 s) | 66× | 1.0 s (1.0 s to 1.1 s) | 29× |
| TOML | **xfmt** | 23 ms (21 ms to 27 ms) |  | 98 ms (96 ms to 102 ms) |  |
| TOML | Taplo 0.9.3 | 864 ms (808 ms to 1.0 s) | 38× | 1.0 s (981 ms to 1.5 s) | 11× |
| TOML | Tombi 1.12.1 | 314 ms (308 ms to 320 ms) | 14× | 362 ms (351 ms to 377 ms) | 3.7× |
| YAML | **xfmt** | 24 ms (22 ms to 26 ms) |  | 99 ms (97 ms to 106 ms) |  |
| YAML | yamlfmt 0.21.0 + yamllint 1.38.0 | 13.6 s (13.3 s to 13.8 s) | 578× | 13.5 s (13.3 s to 14.0 s) | 136× |
| YAML | Prettier 3.10.3 + yamllint 1.38.0 | 16.9 s (16.9 s to 17.0 s) | 720× | 18.1 s (17.5 s to 19.6 s) | 182× |
| C | **xfmt** | 37 ms (35 ms to 40 ms) |  | 76 ms (67 ms to 86 ms) |  |
| C | clang-format 23.1.1 + clang-tidy 23.1.1 | 3.1 s (3.1 s to 3.1 s) | 83× | 3.1 s (3.1 s to 3.3 s) | 42× |
<!-- end of benchmark table -->

Times are medians, with the fastest and slowest run in brackets. Each tool uses its default rules and threads and no cache, and the tools take turns. Formatters use a line width of 100. Pairs run one after the other. Pairs with Black, Prettier, yamlfmt or clang-format ran 3 times, and the rest 15 times. Other programs were running on the machine.

Every language uses 1,500 real files, except Rust and C. Clippy and clang-tidy only lint code that compiles, so Rust uses xfmt's own source, with its dependencies already compiled, and C uses 320 source files and their headers from AWS-LC. clang-tidy has no default checks, so it runs its `bugprone` ones.

xfmt fixes some lint findings as it runs. Ruff, Biome, oxlint and ESLint do the same here.

The linters don't check the same things. Clippy checks types as well, which xfmt doesn't do.

`scripts/benchmark.py` runs the benchmark and `scripts/benchmark_chart.py` redraws the chart and this table.

</details>

## Install

Set `target` for your computer, then download the latest release into a folder on your `PATH`:

```sh
target=aarch64-apple-darwin
mkdir -p ~/.local/bin
curl -fsSL "https://github.com/Harville-Labs/xfmt/releases/latest/download/xfmt-$target.tar.gz" | tar -xz -C ~/.local/bin
```

| Computer | `target` |
|---|---|
| Mac with Apple silicon | `aarch64-apple-darwin` |
| Mac with an Intel processor | `x86_64-apple-darwin` |
| Linux on Arm | `aarch64-unknown-linux-musl` |
| Linux on Intel or AMD | `x86_64-unknown-linux-musl` |

Windows isn't tested yet, so it has no download. To build xfmt yourself, run `cargo install --git https://github.com/Harville-Labs/xfmt xfmt`.

Every release has a `SHA256SUMS` file. `gh attestation verify FILE --repo Harville-Labs/xfmt` proves that a download was built from this repository.

## pre-commit

Add this to `.pre-commit-config.yaml`, with `rev` set to the newest release:

```yaml
repos:
  - repo: https://github.com/Harville-Labs/xfmt
    rev: v0.1.0
    hooks:
      - id: xfmt
```

The hook formats the staged files and fails the commit if it changed anything or found a problem. Stage the changes and commit again. `xfmt-check` is the same hook without the formatting.

## Editors

`xfmt --lsp` is a language server. It shows findings as you type, before you save, and formats to exactly what `xfmt` would write.

- **VS Code and Cursor**: download `xfmt-vscode.vsix` from the [latest release](https://github.com/Harville-Labs/xfmt/releases/latest) and install it, as shown in [docs/editors.md](docs/editors.md). It isn't in the marketplace.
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

## Mistakes in Python, TypeScript and JavaScript

Among other things, xfmt reports these, also in the scripts of Svelte and Vue files:

- `same-operands`: `a and a`, or `a.b == a.b`. Tests may do this on purpose, so it skips them.
- `unused-variable`: a name that nothing reads. It ignores names that start with `_`.
- `duplicate-case`: a condition or a `case` that an earlier branch already has.
- `useless-catch`: an `except` or `catch` that only raises the error again.
- `missing-raise`: `ValueError("...")` or `new Error("...")` on its own, without `raise` or `throw`.
- `missing-interpolation`: `"no {name}"` in an error or a log line, without the `f` or the backticks.
- `useless-expression`: a line that does nothing, such as `a == b` or `expect(a).toBeNull;`.

`missing-return` is only for TypeScript and JavaScript: `a.map(...)` or `a.filter(...)` with a callback that never returns anything.

And these are only for Python:

- `constant-condition`: `if False:`, or `if a == "b" or "c":`.
- `raised-text`: `raise "text"`, which fails with a `TypeError`.
- `format-arguments`: a text with more or fewer placeholders than values.
- `loop-mutation`: `a.remove(b)` in a loop over `a`, which makes the loop skip items.
- `loop-closure`: a `lambda` stored in a loop that will only see the loop's last value.
- `unclosed-file`: `open(...).read()`, which never closes the file.
- `strip-characters`: `a.lstrip("data:")`, which removes any of those characters.
- `blocking-request`: `requests.get(...)` in an `async` function.

## Mistakes in Rust, C and C++

xfmt reports the mistakes that can be seen without knowing any types, so that you need only the compiler beside it. Among other things, it reports these in all three languages:

- `identical-branches`: an `if` and its `else` that do the same.
- `duplicate-case`: a condition or a `case` that an earlier branch already has.
- `same-operands`: `a.b == a.b`, or `a && a`.
- `single-iteration`: a loop that always stops in its first round.

In Rust:

- `unwrap`: outside tests, return the error with `?` or say why it can't happen with `expect`. Locks and fixed text are exempt.
- `question-mark`: a `match` that does what `?` does.
- `lock-across-await`: a lock from `std` that is still held at an `.await`.
- `blocking-sleep`: `thread::sleep` in `async` code.
- `missing-truncate`: a file opened to be written that keeps the end of its old content.
- `owned-parameter`: `&String`, `&Vec<T>` or `&PathBuf` as a parameter.
- `static-lifetime`: `'static` in the type of a constant, where it is implied.
- `skipped-test`: `#[ignore]` without a reason.

In C and C++:

- `fallthrough`: a `case` that runs on into the next one and doesn't say so.
- `macro-parentheses`: a macro that the operators around it can split.
- `lost-realloc`: `a = realloc(a, n)`, which loses the memory when it fails.
- `unbounded-write`: `gets`, `strcpy`, `sprintf`, or `scanf` with a plain `%s`.
- `duplicate-include`: a header that is included twice.

## License

[MIT](LICENSE)
