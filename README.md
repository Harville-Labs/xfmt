# xfmt

One command that formats and lints a whole repository, built for code written by agents.

```sh
xfmt ./path
```

It formats files in place, fixes what is safe to fix, and prints only the findings that are left. No output means the code is clean.

**[Read the documentation](https://harville-labs.github.io/xfmt/)**

- **Formats and lints** Python, TypeScript, JavaScript, Rust, Swift, C, C++, Go, Luau, shell, YAML, TOML, JSON, CSS, Svelte, Vue, Dockerfiles and Terraform. [Other languages](https://harville-labs.github.io/xfmt/languages/) get less.
- **Catches** bugs, security mistakes, and the shortcuts agents take, such as swallowed errors, `any`, skipped tests and needless comments. [See the rules](https://harville-labs.github.io/xfmt/rules/).
- **Runs** [in CI](https://harville-labs.github.io/xfmt/ci/), as a pre-commit hook, and [in editors](https://harville-labs.github.io/xfmt/editors/).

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

Or build it with Rust:

```sh
cargo install xfmt --locked
```

## GitHub Actions

```yaml
- uses: actions/checkout@v7
- uses: Harville-Labs/xfmt@v0.6.0
```

## Speed

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/benchmark-dark.svg">
  <img alt="Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, clang-format with clang-tidy, yamlfmt and Prettier with yamllint, Taplo, Tombi, gofmt with golangci-lint, Stylelint with oxfmt or Prettier, and shfmt with ShellCheck. The numbers are on the speed page of the documentation." src="docs/benchmark-light.svg">
</picture>

[The times and how they were measured](https://harville-labs.github.io/xfmt/speed/)

## License

[MIT](LICENSE)
