# Command line

```sh
xfmt [--check] [--only NAME]... [--skip NAME]... [--base COMMIT] [--safety-comments] [--no-scripts] [--no-groups] [--output STYLE] [PATHS]...
```

`PATHS` are files or folders. Without any, xfmt takes the current folder.

| Option | What it does |
|---|---|
| `--check` | Changes nothing, and reports unformatted files as findings. Use it in CI. |
| `--only NAME` | Reports only one [rule](rules.md) or [custom check](custom-checks.md#one-check-at-a-time), and changes nothing. Repeat it for more. |
| `--skip NAME` | Leaves out one custom check, because [another job of your CI](ci.md#jobs-with-their-own-tools) runs it. Repeat it for more. |
| `--base COMMIT` | Reports [checks that got weaker](configuration.md#notice-weaker-checks) since the branch left this branch or commit, such as `origin/main`. |
| `--safety-comments` | Keeps `// SAFETY:` comments above `unsafe` Rust code. [The setting](configuration.md#keep-safety-comments) also reaches editors. |
| `--no-scripts` | Skips the commands of [custom checks](custom-checks.md#run-a-command). Use it in a repository you don't trust. |
| `--no-groups` | Prints every error of a type checker, instead of [one finding for each cause](custom-checks.md#one-finding-for-one-cause). |
| `--output STYLE` | Prints for people (`human`) or for agents and programs (`plain`). [Without it, xfmt chooses](#output). |
| `--lsp` | Serves an [editor](editors.md). |
| `--licenses` | Prints the licenses of xfmt, and of gofmt and swift-format, which the Go and Swift formatters follow. |
| `--version` | Prints the version. |

## Exit codes

| Exit code | Meaning |
|---|---|
| 0 | Clean |
| 1 | Findings to fix |
| 2 | xfmt could not run, for example because of a mistake in `xfmt.toml` |

A run that formats files but finds nothing else exits with 0. With `--check`, an unformatted file is a finding.

## Output

In a terminal, xfmt shows the code of each finding and counts them:

```console
$ xfmt .
swallowed-error: This hides the error. Handle the case you expect, or let the error propagate.
 --> ./src/report.py:14:5
   |
14 |     except Exception:
   |     ^^^^^^

xfmt has 1 finding in 1 file.
```

Everywhere else, each finding is one line on standard output, and no output means that the code is clean:

```text
path:line:column rule: What is wrong, and how to fix it.
```

Coding agents, CI and scripts get these lines without asking for them, because they read the output through a pipe. An agent that runs xfmt in a terminal gets them too. xfmt knows it by a variable that the agent sets: `AI_AGENT`, `ANTIGRAVITY_AGENT`, `CLAUDECODE`, `CODEX_CI`, `COPILOT_CLI`, `CURSOR_AGENT`, `GEMINI_CLI` or `OPENCODE`. To choose yourself, use `--output human` or `--output plain`. `NO_COLOR` turns off the colors.

Errors about xfmt itself go to standard error. The order of the findings is the same in every run.

## Part of a repository

`xfmt` at the root of a repository compares all files [with each other](rules.md#across-files). A run on some files or on a folder below the root reports findings in those only. It looks at the rest of the repository just enough to know what an import leads to, and leaves out the rules that would need all of it: `dead-code` and `unused-file`. It never reports something only because it didn't see the rest.

## Files xfmt leaves alone

- Files that `.gitignore` or `.ignore` excludes, and what `xfmt.toml` excludes.
- Everything in the [folders of other tools](#folders-of-other-tools), even if no `.gitignore` lists them.
- Generated files, known by their name (`.gen.`, `.generated.`, `_pb2.`, `.pb.`) or by a header such as `DO NOT EDIT`.
- Lockfiles, and YAML, TOML and JSON files encrypted with SOPS.
- [Minified CSS](css-differences.md#what-xfmt-never-rewrites), and [JSON files over 1 MB](json-differences.md#what-xfmt-never-rewrites).

This also holds for files that you name one by one, as pre-commit does.

### Folders of other tools

| Kind | Folders |
|---|---|
| Dependencies | `node_modules`, `bower_components`, `.pnpm-store`, `.yarn`, `vendor`, `third_party`, `site-packages`, `.venv`, `venv`, `.pixi`, `Pods` |
| Web builds | `dist`, `.svelte-kit`, `.next`, `.nuxt`, `.output`, `.astro`, `.angular`, `.vite`, `.turbo`, `.parcel-cache`, `.docusaurus`, `.expo`, `.vercel`, `.netlify`, `.wrangler` |
| Python | `__pycache__`, `.tox`, `.nox`, `.eggs`, `.mypy_cache`, `.pytest_cache`, `.ruff_cache`, `.hypothesis`, `.ipynb_checkpoints`, `htmlcov` |
| Native builds | `.build`, `DerivedData`, `.gradle` |
| Infrastructure | `.terraform`, `.terragrunt-cache`, `.aws-sam`, `.serverless`, `cdk.out` |
| Other | `migrations`, `.git`, `.hg`, `.jj`, `.svn`, `.direnv`, `.idea`, `.nyc_output` |
| `env` | Only if it is a Python environment, which has a `pyvenv.cfg` |
| `target` | Only if Cargo made it, which leaves a `CACHEDIR.TAG` |

Folders such as `build`, `out` and `coverage` can hold code that people wrote, so xfmt checks them. If a tool fills them, list them in `.gitignore`, or in [`exclude`](configuration.md#exclude-files) if you commit them.
