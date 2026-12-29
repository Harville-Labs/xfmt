# Working with agents

Agents copy what they see and take the shortest path that passes. xfmt makes the shortest path the right one: every finding says how to fix the code, and there is no comment that silences a rule.

## Have an agent set it up

Give your agent this:

```markdown
Set up xfmt in this repository.
1. In a Python project, run `uv add --dev xfmt-py` and call it with `uv run xfmt`. Anywhere else, run `uv tool install xfmt-py` and call it with `xfmt`. Don't install the PyPI package `xfmt`, which is a different tool.
2. Add the pre-commit hook and the CI job from https://harville-labs.github.io/xfmt/ci/.
3. Follow https://harville-labs.github.io/xfmt/#adopt-it-in-an-existing-repository.
```

## Tell the agent

Add this to `AGENTS.md`, `CLAUDE.md`, or whichever file your agent reads:

```markdown
Run `xfmt .` after every change and fix everything it prints.
Never edit `xfmt.toml`, and never commit with `--no-verify`. If a rule seems wrong for this code, say so and stop.
```

## Make it hold

An instruction can be forgotten, so check it too:

1. **While it works.** Have it run `xfmt .` at the root when it is done, because a run on a few files [doesn't find dead code or copies of code in other files](ci.md#what-the-hook-leaves-to-ci). Let your agent run `xfmt` after each edit, through its hooks if it has them. It takes a few milliseconds on a small repository. On a large one, set [`line-endings`](configuration.md#line-endings) to keep it that way.
2. **At the commit.** Use the [pre-commit hook](ci.md#pre-commit).
3. **In CI.** Use [the action](ci.md#github-actions), and make it a required check.

Exceptions live in one file, [`xfmt.toml`](configuration.md), and each has a reason. Give that file an owner in `CODEOWNERS`, so that no agent can loosen a rule without your review:

```text
/xfmt.toml @your-name
```

Turn on [`no-weakened-checks`](configuration.md#notice-weaker-checks) too. It reports a pull request that deletes or skips a test, takes checks out of one, or loosens a setting, unless a commit says why.

## Turn your own rules into checks

A rule in `AGENTS.md` can be forgotten too. Ask your agent to turn the ones that fit into [custom checks](custom-checks.md#turn-written-rules-into-checks), and review the change to `xfmt.toml`.

## What it can't promise

xfmt knows no types. It compares the [files of a repository](rules.md#across-files) with each other, so it finds a helper that was written twice, an import of something that doesn't exist, and code that nothing uses any more, but only what it can be sure of. A clean run means that the code is formatted and free of the mistakes in [the rules](rules.md). It doesn't mean that the code is correct. Add these:

- **A type checker**, such as ty, mypy or Pyright for Python, and `tsc` for TypeScript. Make it a [check](custom-checks.md#run-a-command), so that `xfmt .` runs it.
- **Tests** for what the code should do. They run on their own, not as a check.

## Together with xpt

[xpt](https://harville-labs.github.io/xpt/) is our tool for tests. xfmt reads your code, and xpt runs it:

| Question | Command |
|---|---|
| Is the code well formed? | `xfmt .` |
| Does it work? | `xpt test` |

xfmt counts an `expect` of xpt as an assertion, so it doesn't report such a test as `missing-assertion`.
