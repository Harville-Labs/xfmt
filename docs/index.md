# xfmt

One command that formats and lints a whole repository, built for code written by agents.

```sh
xfmt ./path
```

It formats every file it knows in place, fixes what is safe to fix, and prints what is left. An agent gets one line for each finding, and no output if the code is clean. [In a terminal](command-line.md#output), you also see the code.

```console
$ xfmt .
src/report.py:14:5 swallowed-error: This hides the error. Handle the case you expect, or let the error propagate.
src/report.py:31:22 comment: Delete this comment. If the code needs it, rename, extract, or add a type or test instead.
web/src/user.ts:8:21 untyped-escape: Use the real type. For outside data, parse `unknown` with a schema.
```

- **One tool for the repository.** Python, TypeScript, JavaScript, Rust, C, C++, Go, Luau, shell, YAML, TOML, JSON and CSS get a full formatter and linter. [Other languages](languages.md) get less.
- **Fast.** It formats and lints 1,500 formatted Python files in 49 ms. [See the benchmark](speed.md).
- **Strict from the start.** The [rules](rules.md) catch bugs, security mistakes, and the shortcuts agents take: swallowed errors, `any`, skipped tests, leftover debugging, and comments that restate the code.
- **Yours too.** Write your team's own rules as [custom checks](custom-checks.md), or let an agent turn your `AGENTS.md` into them.
- **Safe.** xfmt checks that the result still means the same before it writes a file. If it isn't sure, it leaves the file alone and says so.

## Install

=== "Python project"

    ```sh
    uv add --dev xfmt-py
    uv run xfmt .
    ```

=== "Any project, with uv"

    ```sh
    uv tool install xfmt-py
    xfmt .
    ```

=== "Mac with Apple silicon"

    ```sh
    mkdir -p ~/.local/bin
    curl -fsSL https://github.com/Harville-Labs/xfmt/releases/latest/download/xfmt-aarch64-apple-darwin.tar.gz | tar -xz -C ~/.local/bin
    ```

=== "Mac with an Intel processor"

    ```sh
    mkdir -p ~/.local/bin
    curl -fsSL https://github.com/Harville-Labs/xfmt/releases/latest/download/xfmt-x86_64-apple-darwin.tar.gz | tar -xz -C ~/.local/bin
    ```

=== "Linux on Intel or AMD"

    ```sh
    mkdir -p ~/.local/bin
    curl -fsSL https://github.com/Harville-Labs/xfmt/releases/latest/download/xfmt-x86_64-unknown-linux-musl.tar.gz | tar -xz -C ~/.local/bin
    ```

=== "Linux on Arm"

    ```sh
    mkdir -p ~/.local/bin
    curl -fsSL https://github.com/Harville-Labs/xfmt/releases/latest/download/xfmt-aarch64-unknown-linux-musl.tar.gz | tar -xz -C ~/.local/bin
    ```

=== "With Cargo"

    ```sh
    cargo install xfmt --locked
    ```

!!! warning "The PyPI package is `xfmt-py`"

    The command is `xfmt`, but the PyPI package called `xfmt` is a different tool.

If you installed xfmt from a download before, add `--force` to `uv tool install` to replace it. To run it once without installing it, use `uvx --from xfmt-py xfmt .`. In a Python project, `uv.lock` gives everyone the same version, and [the hook and CI](ci.md#python-projects) can use it too.

For the downloads, `~/.local/bin` has to be on your `PATH`. The Linux builds need no libraries, so they also run in Alpine containers. Windows isn't tested yet, so it has no build.

## Adopt it in an existing repository

1. **Turn on the [pre-commit hook](ci.md#pre-commit).** From now on, every file that a commit modifies has to be clean as a whole, old findings included. Files that nobody touches never block a commit.
2. **Format everything in one commit.** Run `xfmt .` on a clean checkout, look at the diff, and run your tests. The hook would stop this commit because of the old findings, so use `git commit --no-verify` this once. To keep `git blame` useful, add the commit to `.git-blame-ignore-revs`.
3. **Work through what is left.** `xfmt --check` lists it. Fix a finding, or [allow the rule](configuration.md#allow-a-rule) for some paths with a reason. Old folders can have [higher limits](configuration.md#settings-for-some-paths), and files that another formatter owns can be [linted only](configuration.md#lint-without-formatting).
4. **Turn on [the full check in CI](ci.md).** It fails until step 3 is done, so make it a required check only then.
