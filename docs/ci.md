# Continuous integration

Check the whole repository with `xfmt --check`. The [pre-commit hook](#pre-commit) checks the files of each commit, and CI makes sure that nothing got past it. `xfmt --check` changes nothing, prints one line per finding, and exits with 1 if there is any. It needs no network, configuration, cache or language toolchain, except for what your own [commands](custom-checks.md#run-a-command) need.

## GitHub Actions

```yaml
name: xfmt
on:
  pull_request:
  push:
    branches: [main]

permissions:
  contents: read

jobs:
  xfmt:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: Harville-Labs/xfmt@v0.10.0
```

The action downloads the xfmt release of the same version, compares its checksum, and runs `xfmt --check`. Findings show up on the changed lines of a pull request. GitHub shows at most ten of them per step, and the log has them all.

| Input | Default | Meaning |
|---|---|---|
| `paths` | `.` | Files and folders to check, separated by spaces |
| `args` | | More arguments, such as `--safety-comments` |

It runs on Linux and macOS runners. Later steps of the job can call `xfmt` too. To pin the action, use a commit hash instead of the tag. It then installs the version of that commit. If you set [`required-version`](configuration.md#pin-the-version), use the tag of the same version.

### Jobs with their own tools

If `xfmt.toml` [runs other tools](custom-checks.md#run-a-command), either install them in the job before xfmt, or give them a job of their own:

```yaml
jobs:
  xfmt:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: Harville-Labs/xfmt@v0.10.0
        with:
          args: --skip types

  types:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: astral-sh/setup-uv@v7
      - uses: Harville-Labs/xfmt@v0.10.0
        with:
          args: --only types
```

The first job runs every check except `types`, so it needs no Python, and a check that you add later runs there without a change to your CI. On your computer, `xfmt .` still runs everything.

Errors with [one cause](custom-checks.md#one-finding-for-one-cause) are one finding here too. To mark every place in the pull request, add `--no-groups` to `args`.

### Weaker checks

[`no-weakened-checks`](configuration.md#notice-weaker-checks) compares a pull request with the branch that it goes into, so the job needs the history:

```yaml
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0
      - uses: Harville-Labs/xfmt@v0.10.0
        with:
          args: --base origin/main
```

Without the history, xfmt says that it compared nothing and passes. With `--base`, that is an error, and removing the setting is reported too. After a push to `main` there is nothing to compare. In GitLab, set `GIT_DEPTH: 0`.

## GitLab CI

```yaml
xfmt:
  image: alpine:3
  variables:
    XFMT_VERSION: v0.10.0
  before_script:
    - apk add --no-cache curl
    - curl -fsSL "https://github.com/Harville-Labs/xfmt/releases/download/$XFMT_VERSION/xfmt-x86_64-unknown-linux-musl.tar.gz" | tar -xz -C /usr/local/bin
  script:
    - xfmt --check .
```

The same three commands work in any other system. Name a version instead of `latest`, so that a new rule can't fail a build that you didn't touch.

## pre-commit

```yaml
repos:
  - repo: https://github.com/Harville-Labs/xfmt
    rev: v0.10.0
    hooks:
      - id: xfmt
```

The hook formats the files that the commit modifies, and fails the commit if it changed anything or found a problem. Stage the changes and commit again. It checks each of these files as a whole, so old findings in them count too. A renamed file counts as modified. Files that the commit doesn't touch never block it. `xfmt-check` is the same hook without the formatting.

The first run on each computer downloads the `xfmt-py` wheel of the same version from PyPI, so it needs no Rust. To use the xfmt that is already installed instead, write the hook yourself:

```yaml
repos:
  - repo: local
    hooks:
      - id: xfmt
        name: xfmt
        entry: xfmt
        language: system
        types: [text]
        require_serial: true
```

## Python projects

If `xfmt-py` is in the development dependencies, the hook and CI can run the version in `uv.lock`, so there is only one place to upgrade:

```yaml
repos:
  - repo: local
    hooks:
      - id: xfmt
        name: xfmt
        entry: uv run --locked xfmt
        language: system
        types: [text]
        require_serial: true
```

In CI, run `uv run --locked xfmt --check .` after `astral-sh/setup-uv`. The [action](#github-actions) is the better choice if you want findings on the changed lines of a pull request.

## Stay on the latest version

A new version can add rules, so let a pull request bring it in rather than a build that you didn't touch. With [Renovate](https://docs.renovatebot.com/), add this preset to `extends`:

```json
{
  "extends": ["config:recommended", "github>Harville-Labs/xfmt//renovate/default"]
}
```

Each release then gets one pull request that changes `required-version` in `xfmt.toml`, the GitHub action, the `rev` of the pre-commit hook, and `xfmt-py`. It merges itself when all checks pass. If the new version finds something, it stays open until you fix that. It only merges itself if CI runs on pull requests, and if your branch rules let Renovate merge without a review.

If another bot updates the rest, or nothing does, use `github>Harville-Labs/xfmt//renovate/only` alone. It updates xfmt and nothing else. Tell Dependabot to `ignore` `Harville-Labs/xfmt`, because it can't change `xfmt.toml`.

## What the hook leaves to CI

The full run in CI compares all files [with each other](rules.md#across-files). The hook sees only the files of the commit, so it leaves this to CI:

- **`dead-code` and `unused-file`.** Whether anything uses a function takes all files to tell.
- **Copies of code in files that the commit doesn't touch.** The hook compares only the files of the commit.
- **Commands of [custom checks](custom-checks.md#where-checks-run) without `paths`.** The hook runs only those whose `paths` match a file of the commit.
- **Layers of files that the commit doesn't touch.** The hook checks the [layers](configuration.md#keep-layers-apart) of the files in the commit, and reads what they import to follow the chains. If you add a forbidden import to a helper, the hook passes unless the helper is in the layer itself, and CI reports the files that reach it.
- **[Weaker checks](#weaker-checks).** The reason for one is in the commit message, which doesn't exist yet when the hook runs.
- **What a commit breaks elsewhere.** If you delete a function that an untouched file imports, the hook passes, and CI reports `missing-export` in the file that imports it.

Give `xfmt --check` the root of the repository in CI, not a list of changed files.

## Verify a download

Every release has a `SHA256SUMS` file. This proves that a download was built from the repository:

```sh
gh attestation verify xfmt-x86_64-unknown-linux-musl.tar.gz --repo Harville-Labs/xfmt
```
