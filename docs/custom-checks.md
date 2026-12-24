# Custom checks

Every team has rules of its own, such as "use the logger" or "only `billing/` talks to the payment provider". Write them in `xfmt.toml`, and xfmt enforces them like its own [rules](rules.md).

```toml
[[check]]
name = "no-print"
message = "Use the logger, so the output has a level."
paths = ["/src/**/*.py"]
forbid = "print(...)"
bad = "print(user)"
good = "log.info(user)"
```

```console
$ xfmt .
src/report.py:14:5 no-print: Use the logger, so the output has a level.
```

There are three kinds:

| Key | Use it for |
|---|---|
| [`forbid`](#forbid-code) | Code that must not appear, such as a call |
| [`forbid-import`](#forbid-an-import) | A package or folder that some code must not import |
| [`run`](#run-a-command) | Everything else, with a tool such as a type checker or a script of your own |

## Keys of a check

| Key | Needed | Meaning |
|---|---|---|
| `name` | Always | Lower-case words with dashes. It can't be the name of another check or of a rule in xfmt. |
| `message` | For `forbid` and `forbid-import` | What to do instead. An agent acts on this text, so name the replacement. |
| `paths` | For `forbid` and `forbid-import` | Which files to check, in `.gitignore` syntax from the root of the repository |
| `bad`, `good` | For `forbid` and `forbid-import` | Code that the check has to report, and code that it must not report. Both are a text or a list of texts. |

**`paths`** needs entries that end in a kind of file, such as `*.py`, so that xfmt knows which languages to read. An entry that starts with `!` leaves files out: `["*.py", "!/scripts/", "!test_*.py"]`.

**`bad` and `good`** are tested on every run and in every language of `paths`. If the check misses a `bad` or reports a `good`, the run stops with exit code 2 before any file changes, and shows the example. With several patterns, each one needs a `bad` of its own.

## Forbid code

`forbid` is a piece of code, or a list of them. xfmt compares it word by word, so spaces and line breaks don't matter, and it never matches inside comments or strings.

```toml
[[check]]
name = "one-http-client"
message = "Use `client` from src/http.py, which retries and logs."
paths = ["/src/**/*.py", "!/src/http.py"]
forbid = ["requests.get(...)", "requests.post(...)"]
bad = ["requests.get(url, timeout=5)", "requests.post(url, json=data, timeout=5)"]
good = "client.get(url)"
```

`...` stands for anything, or nothing:

| Pattern | Matches | Doesn't match |
|---|---|---|
| `print(...)` | `print()`, `print(a, f(b))` | `page.print(a)`, `def print(a):` |
| `.unwrap()` | `file.open().unwrap()` | `unwrap()` |
| `datetime.utcnow()` | `datetime.utcnow()`, `dt.datetime.utcnow()` | `datetime.now()` |
| `run(..., shell=True)` | `run(shell=True)`, `run(a, b, shell=True)` | `run(a)`, `run(a, shell=True, b=1)` |
| `run(..., shell=True, ...)` | Those two, and `run(a, shell=True, b=1)` | `run(a, shell=False)` |
| `raise ValueError("...")` | `raise ValueError('No name')` | `raise ValueError(text)` |
| `fetch("https://...")` | `fetch("https://example.com")` | `fetch(url)` |

- **Inside brackets,** `...` reaches as far as the closing bracket. Next to a comma it stands for whole arguments.
- **Outside brackets,** it stays within the statement.
- **In a string,** it stands for any text. A string in plain quotes matches any kind of string. Write `f"..."` or backticks to match only that kind.
- **A call of a bare name,** such as `print(...)`, doesn't match a method or a function definition with that name. Start with a dot to match a method: `.print(...)`.
- **A `...` in the code itself,** such as a spread, has no pattern of its own, because `...` matches it together with everything else.

Patterns work in every language that [xfmt reads](languages.md), and in the scripts and the markup of Svelte and Vue components.

## Forbid an import

To keep folders of the repository apart, or a package in one folder, use a [layer](configuration.md#keep-layers-apart). It needs no examples, works in Rust too, and sees an import that hides behind another file. `forbid-import` is for the rest, such as a package that nobody should use. Editors show it while you type.

A pattern for `import billing` misses `from billing import pay`. `forbid-import` finds every way to import a module or anything below it:

```toml
[[check]]
name = "billing-owns-payments"
message = "Call the functions in src/billing instead."
paths = ["*.ts", "*.svelte", "!/src/billing/"]
forbid-import = "stripe"
bad = ["import Stripe from 'stripe'", "const stripe = require('stripe')"]
good = "import { pay } from '../billing/pay'"
```

Write a package or module as the code imports it, such as `stripe`, `app.internal` or `example.com/app/internal`. For a folder of the repository that code imports by a relative path, write its path with a `/` in front:

```toml
[[check]]
name = "components-stay-off-the-server"
message = "Load the data in +page.server.ts, and pass it in as a prop."
paths = ["/src/components/**/*.svelte"]
forbid-import = "/src/server"
bad = "import { db } from '../server/db'"
good = "import { format } from '../text/format'"
```

To forbid a Go package but not the ones below it, such as `net` but not `net/url`, write its import as a pattern: `forbid = '"net"'`.

It works in Python, TypeScript, JavaScript, Svelte, Vue and Go. In other languages, write the import as a `forbid` pattern, such as `use billing::...`. An alias from `tsconfig.json`, such as `$lib/server`, counts as a package name, so list it next to the folder.

## Run a command

`run` makes a command part of xfmt, such as a type checker, Clippy, cargo-deny or a script of your own. Linters and formatters for the languages that xfmt supports don't belong here, because xfmt [replaces them](replace-your-tools.md):

```toml
[[check]]
name = "types"
run = "uv run ty check"
paths = ["*.py", "/pyproject.toml"]

[[check]]
name = "web-types"
run = "pnpm exec svelte-check"
directory = "web"
timeout = 300

[[check]]
name = "migrations-are-numbered"
message = "Name migrations 0001_name.sql."
paths = ["/migrations/"]
run = "scripts/check-migrations.sh"
```

```console
$ xfmt .
src/report.py:12:9 types: error[invalid-assignment]: Object of type `str` is not assignable to `int`
```

| Key | Needed | Meaning |
|---|---|---|
| `run` | Always | The command. `sh` reads a text with a space in it, so `&&`, pipes and variables work. A text without a space names a program or a script in the repository. A list, such as `["uv", "run", "ty", "check"]`, starts the program without a shell. |
| `fix` | No | A command that repairs what it can. See [below](#repair-files). |
| `message` | No | What to do instead. Leave it out for a tool that explains itself. |
| `directory` | No | The folder to run in, from the root of the repository |
| `timeout` | No | How many seconds it may take. The default is 60. |

!!! warning

    A command is code from the repository, and `xfmt` runs it with your rights. In a repository that you don't trust, use `xfmt --no-scripts`.

All commands run at the same time and without input, after xfmt has formatted the files. If a program is missing, can't start or takes too long, the run ends with exit code 2 and says why.

What its result means:

- **Exit code 0** passes, whatever it prints.
- **Any other exit code** fails. The places that the output names become findings in those files, with the `message` in front.
- **Without places,** the check becomes one finding in `xfmt.toml`, followed by up to 20 lines of the output.

xfmt finds places in the formats that most tools print:

| Format | For example |
|---|---|
| `path:line:column: text`, with or without the column | `grep -n`, mypy, SwiftLint, most scripts |
| `path(line,column): text` | `tsc` |
| A message, and `--> path:line:column` below it | ty, rustc, Clippy, cargo-deny |
| A path, and `line:column text` below it | vue-tsc and other tools with one heading per file |
| A place, and `Error: text` below it | svelte-check |
| An indented `path:line:column - error: text` | Pyright |

For example, this script reports every SQL file without a number:

```sh
#!/bin/sh
status=0
for file in migrations/*.sql; do
  case "$file" in
  migrations/[0-9][0-9][0-9][0-9]_*) ;;
  *)
    echo "$file:1:1 This has no number."
    status=1
    ;;
  esac
done
exit "$status"
```

A command has no `bad` and `good`, so try it on a file that breaks the rule.

### One finding for one cause

One wrong annotation on a shared function can give an error at every call. If a type checker reports three or more errors with the same cause, xfmt prints them as one finding:

```console
$ xfmt .
src/rows.py:14:10 types: 13 errors with `width` of `area`, which is declared here, at src/cli.py:11:17, src/cli.py:11:30, src/build.py:15:16 and 10 more (`xfmt --only types --no-groups` lists all): error[invalid-argument-type]: Argument to function `area` is incorrect: Expected `str`, found `Literal[3]`
```

The number counts every error that the finding stands for. `--no-groups` prints each error on a line of its own. Exceptions and runs on some files work per error, so an error that you don't see otherwise isn't counted either.

| What the errors share | Where the finding stands |
|---|---|
| A parameter that the arguments of several calls don't fit, or a call with too many arguments or too few | At the function |
| A value that one function returns, such as `None` where the code expects a row | At the first error. It names the function and its place. |
| A field or method that a type of the project doesn't have | At the first error. It names the type and its place. |
| A module that isn't installed | At the first error |
| A name that a file uses but doesn't declare | At the first error in each file |

xfmt groups only what it has proof for. The function or type has to be the only one in the project with that name and with the types from the error, unless the checker prints its place, as ty and rustc do. Errors stay separate if the arguments have a name in common, because then that may be the mistake, and if they are only sometimes `None`. A wrong annotation on a field or a variable is never recognized as a cause. If a type doesn't have a field, the type may be fine and the function that returns it too general, so look at both.

It knows the default output of ty, mypy, Pyright, `tsc`, svelte-check, `go vet`, `go build` and `cargo check`. JSON output and `mypy --pretty` aren't grouped, and neither is anything that another tool prints. `go vet` stops at the first type error of each package, so there is rarely something to group. Clippy's own lints are never grouped.

### What belongs in a check

A check reads code. A type checker, a dependency audit or a script that compares files all fit.

Don't run your tests as a check. They run your code, take longer, and would then run at every commit and again in CI. Give them their own command and their own CI job. [xpt](https://harville-labs.github.io/xpt/) runs the tests of a repository in Python, TypeScript, Go and Rust with one command, `xpt test`.

### Repair files

`fix` lets a formatter for a language that xfmt doesn't format, such as Swift, run as part of `xfmt .`:

```toml
[[check]]
name = "swift-format"
paths = ["*.swift"]
run = "swift-format lint --strict --recursive Sources"
fix = "swift-format format --in-place --recursive Sources"
```

It runs after xfmt has formatted the files, and before `run` reports what is left. Its exit code doesn't matter. `xfmt --check`, `--only`, `--no-scripts` and editors never start it.

### One check at a time

`xfmt --only types` reports only what the check `types` finds, runs no other command, and changes nothing. It also takes the name of a [rule](rules.md), and works more than once: `xfmt --only types --only web-types`.

Use it if your CI has a job for each tool. The command stays in `xfmt.toml`, and every job calls it by its name. [Continuous integration](ci.md#jobs-with-their-own-tools) shows how.

## Where checks run

| Run | `forbid` and `forbid-import` | `run` |
|---|---|---|
| The whole repository, such as in CI | Yes | Yes |
| Some files or folders, such as in the [pre-commit hook](ci.md#pre-commit) | In those files | Only commands whose `paths` match one of the files. Findings in other files are left out. |
| An [editor](editors.md) | Yes | No |

A command without `paths` waits for a run on the whole repository. The commands of a repository inside another, such as a submodule, run only if you name that repository.

The other settings keep their meaning:

- `exclude` leaves files out of patterns, but not out of commands, because each tool chooses its own files. To drop what a command reports in some files, name the check in an `[[allow]]`.
- A pattern doesn't look for code inside strings, such as in `"\(key())"` in Swift. A command such as `git grep` does.
- Patterns don't reach [the files that xfmt always leaves alone](command-line.md#files-xfmt-leaves-alone), such as those in `migrations`. A script can report them.
- `format = false` turns off formatting, not checks.
- An exception goes in [`[[allow]]`](configuration.md#allow-a-rule), with the name of the check as its `rule`.
- If the `paths` of a check match no file, a run on the whole repository reports it as `stale-setting`.

## What a pattern can't see

xfmt reads words, not types:

- A renamed import gets past a pattern. After `from requests import get`, a call is only `get(url)`. Forbid that import too if it matters.
- It finds what is there, not what is missing. "Every route has a test" needs a script.
- Comments and file names need a script as well.

## Turn import checks into layers

A `forbid-import` that is about folders gets shorter as a [layer](configuration.md#keep-layers-apart):

```toml
[[check]]
name = "tools-stand-alone"
message = "The tools ship on their own. Move what both need into them."
paths = ["/tools/**/*.go"]
forbid-import = ["example.com/app/internal", "example.com/app/api", "example.com/app/cmd"]
bad = [
  'import "example.com/app/internal/login"',
  'import "example.com/app/api/v1"',
  'import "example.com/app/cmd/server"',
]
good = 'import "example.com/app/tools/task"'
```

```toml
[[layer]]
name = "tools-stand-alone"
message = "The tools ship on their own. Move what both need into them."
paths = ["/tools/"]
may-import = []
```

The layer also covers the next folder that somebody adds. The others change like this:

| Written as a check | As a layer |
|---|---|
| `paths` with a line for each language | The folder, such as `paths = ["/internal/pricing/", "!*_test.go"]` |
| One check that forbids `os` and `net/http`, and a second with `forbid = '"net"'` that spares `net/url` | One layer with `never-import = ["os", "net", "!net/url"]` |
| "Only this folder may use the database client", as a list of all the other folders | `paths` with this folder, and `owns` with the client |
| "Test helpers don't ship", with a `!` for each helper | `paths = ["*_test.go"]`, and `owns` with the folders of the helpers |
| "Prototypes stay apart", with a line for each kind of file | A folder that owns itself |

`never-import` can report more than the check did, because it follows chains. If the way through one folder is meant, such as an interface in front of a client, that folder `owns` the client.

## Turn written rules into checks

Files such as `AGENTS.md` hold rules that an agent can forget. xfmt doesn't read them, but an agent can turn the ones that fit into checks. If you are that agent:

1. **Sort the rules.** One that names code that must not appear becomes `forbid`. One about who may import what becomes a [`[[layer]]`](configuration.md#keep-layers-apart). A package that nobody may use becomes `forbid-import`. One that a short script can decide becomes `run`. Leave out what [a rule in xfmt](rules.md) already covers.
2. **Leave out the rest.** A rule that needs judgment, such as "keep functions simple", stays in the text. A check that only guesses teaches people to work around it.
3. **Write the check.** Take `bad` from a real mistake, if the history has one, and `good` from the code that does it right. Add a `good` for code that looks similar and is allowed.
4. **Run `xfmt --check .` on the whole repository,** and read every finding. If one is allowed by the written rule, make the pattern or `paths` narrower. If it breaks the rule, report it. Don't hide it with an `[[allow]]`.
5. **Try the scripts.** Break the rule in a file, see the finding, and undo it.
6. **Report** which rules became checks, which can't and why, and what the checks found. Shorten the written rules only if you were asked to.

A prompt to paste:

```text
Read https://github.com/Harville-Labs/xfmt/blob/main/docs/custom-checks.md.
Then go through every rule in AGENTS.md. Turn each one that fits into a [[check]] in xfmt.toml,
with real `bad` and `good` examples. Prefer forbid and forbid-import, and use a script only where
they can't express the rule. Don't force rules that need judgment.
Run `xfmt --check .` and look at every finding. Fix the checks that report allowed code, but
don't change other code and don't add exceptions.
At the end, list the rules that became checks, the rules that can't and why, and what the checks
found.
```
