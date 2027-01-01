# xfmt

One command that formats and lints a whole repository, built for code written by agents.

```sh
xfmt ./path
```

It formats files in place, fixes what is safe to fix, and prints only the findings that are left. In a terminal it shows the code of each one. Agents and CI get one line for each, and no output if the code is clean.

**[Read the documentation](https://harville-labs.github.io/xfmt/)**

- **Formats and lints** Python, TypeScript, JavaScript, Rust, Swift, C, C++, Go, Luau, shell, YAML, TOML, JSON, CSS, Svelte, Vue, Dockerfiles and Terraform. [Other languages](https://harville-labs.github.io/xfmt/languages/) get less.
- **Catches** bugs, security mistakes, and the shortcuts agents take, such as swallowed errors, `any`, skipped tests and needless comments. [See the rules](https://harville-labs.github.io/xfmt/rules/).
- **Runs** [in CI](https://harville-labs.github.io/xfmt/ci/), as a pre-commit hook, and [in editors](https://harville-labs.github.io/xfmt/editors/).

## Install

In a Python project, add it to the development dependencies, next to tools such as ty:

```sh
uv add --dev xfmt-py
uv run xfmt .
```

Anywhere else, install it for your user:

```sh
uv tool install xfmt-py
xfmt .
```

The PyPI package is `xfmt-py`, and the command is `xfmt`. The PyPI package called `xfmt` is a different tool.

It has a ready-made program for macOS and for Linux, on Intel, AMD and Arm. If you installed xfmt from a download before, add `--force` to replace it. To run it once without installing it, use `uvx --from xfmt-py xfmt .`.

Without uv, set `target` for your computer, then download the latest release into a folder on your `PATH`:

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

Or build it with Rust:

```sh
cargo install xfmt --locked
```

## GitHub Actions

```yaml
- uses: actions/checkout@v7
- uses: Harville-Labs/xfmt@v0.10.0
```

## Speed

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Harville-Labs/xfmt/main/docs/benchmark-dark.svg">
  <img alt="Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, clang-format with clang-tidy, yamlfmt and Prettier with yamllint, Taplo, Tombi, gofmt with golangci-lint, Stylelint with oxfmt or Prettier, and shfmt with ShellCheck. The numbers are on the speed page of the documentation." src="https://raw.githubusercontent.com/Harville-Labs/xfmt/main/docs/benchmark-light.svg">
</picture>

[The times and how they were measured](https://harville-labs.github.io/xfmt/speed/)

## License

[MIT](https://github.com/Harville-Labs/xfmt/blob/main/LICENSE)
