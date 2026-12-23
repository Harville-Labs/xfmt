# Working with agents

Agents copy what they see and take the shortest path that passes. xfmt makes the shortest path the right one: every finding says how to fix the code, and there is no comment that silences a rule.

## Tell the agent

Add this to `AGENTS.md`, `CLAUDE.md`, or whichever file your agent reads:

```markdown
Run `xfmt .` after every change and fix everything it prints.
Never edit `xfmt.toml`, and never commit with `--no-verify`. If a rule seems wrong for this code, say so and stop.
```

## Make it hold

An instruction can be forgotten, so check it too:

1. **While it works.** Let your agent run `xfmt` after each edit, through its hooks if it has them. It takes a few milliseconds on a small repository. On a large one, set [`line-endings`](configuration.md#line-endings) to keep it that way.
2. **At the commit.** Use the [pre-commit hook](ci.md#pre-commit).
3. **In CI.** Use [the action](ci.md#github-actions), and make it a required check.

Exceptions live in one file, [`xfmt.toml`](configuration.md), and each has a reason. Give that file an owner in `CODEOWNERS`, so that no agent can loosen a rule without your review:

```text
/xfmt.toml @your-name
```

## What it can't promise

xfmt reads one file at a time and knows no types. A clean run means that the code is formatted and free of the mistakes in [the rules](rules.md). It doesn't mean that the code is correct. Keep these next to it:

- **A type checker**, such as ty, mypy or Pyright for Python, and `tsc` for TypeScript.
- **Tests** for what the code should do.
