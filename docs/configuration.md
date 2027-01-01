# Configuration

xfmt works without any. The defaults are strict because agents write the code: no comments, no silenced checks, no dropped errors. Loosen what doesn't fit your project [for a language](#settings-for-a-language), [for some paths](#settings-for-some-paths) or [everywhere](#allow-a-rule). The layout has two settings: how deep a level is and how wide a line may be.

What you can change goes in `xfmt.toml` at the root of the repository, and if you like, [in its folders](#one-file-or-one-per-folder). A mistake in it stops the run before any file changes.

```toml
required-version = "0.10.0"
indent-width = 2
line-width = 120
exclude = ["generated/", "vendor/**/*.css"]
line-endings = "lf"
safety-comments = true

[limits]
file-lines = 800

[language.python]
line-width = 88
allow = { comment = "The data team explains formulas in comments." }

[[allow]]
rule = "comment"
paths = ["docs/examples/**"]
reason = "The examples teach through their comments."
```

## One file, or one per folder

The `xfmt.toml` next to `.git` holds for the whole repository. It counts in every run, in any folder, for any paths, and in the editor. So a file always gets the same settings.

You can keep everything there, with [`[[allow]]`](#allow-a-rule) and [`[[override]]`](#settings-for-some-paths) for some paths. Or you can put what concerns one folder into an `xfmt.toml` in that folder. Both do the same, and you can mix them:

```toml
# web/xfmt.toml
line-width = 120

[[allow]]
rule = "comment"
paths = ["/examples/"]
reason = "The examples teach through their comments."
```

- **Paths** start at the folder of their file. `/examples/` is `web/examples/` here.
- **Exceptions add up.** A file may break a rule if any `xfmt.toml` above it allows that. The same goes for `exclude`.
- **The closest file wins** for widths, limits and `format`, key by key. What it doesn't set comes from the files further out. It also comes before a `[language.NAME]` or an `[[override]]` further out.
- **These keys work in a subfolder:** `allow`, `exclude`, `indent-width`, `language`, `limits`, `line-width` and `override`. An `[[allow]]` can also name a [check](#add-your-own-checks) or a [layer](#keep-layers-apart) from the root. All other keys hold for the whole repository, so they belong at the root.
- **A mistake** in a subfolder stops the run with exit code 2 and leaves the files of that folder alone. A run on files elsewhere doesn't notice it.

Where a repository starts:

- **A repository inside another**, such as a submodule or a worktree, has its own settings. A run on the outer one also goes through the inner one, unless Git ignores it or `exclude` lists it.
- **Paths from several repositories** in one run each get the settings of their own.
- **Without a `.git`**, the root is the outermost folder with an `xfmt.toml`.

## Pin the version

A new version of xfmt can add rules and change the layout. With `required-version`, everyone on the team gets the same result:

```toml
required-version = "0.10.0"
```

Any other version stops with exit code 2, says which one the repository needs, and links to it. An editor shows the same message in `xfmt.toml` and doesn't format.

It is one exact version, not a range, because two versions in a range can disagree about the same file. To upgrade, [let Renovate do it](ci.md#stay-on-the-latest-version), or change it in one commit together with the version in [CI](ci.md) and the pre-commit hook, and with what the new version changes in your files. Versions before 0.2.0 don't know this key and stop with `unknown field`.

## Indentation and line width

| Key | Default | Allowed |
|---|---|---|
| `indent-width` | 4 in Python, Rust, C, C++, Luau and Lua, and 2 in the rest | 1 to 8 |
| `line-width` | 100 | 40 to 320 |

Both apply to every language that xfmt [formats](languages.md) except Go, and to the code that its automatic fixes write. Without `indent-width`, each language keeps its own default. Setting it gives all of them the same depth, except those with [a width of their own](#settings-for-a-language). The indentation is always made of spaces.

Go ignores both settings. It gets tabs and no line limit, because that is what gofmt writes and what Go projects check for.

YAML sets the upper limit of 8, because a block of text can only name its depth with one digit. In lines under 40 columns, most nested code no longer fits. Lines over 320 columns come from programs, not people.

Some things have a depth or width of their own:

- **YAML:** what follows a `- ` stays aligned two columns after the dash. Keys below a key get the full `indent-width`.
- **TypeScript and JavaScript:** the branches of a `? :` and the members of a union type stay aligned two columns after their `?`, `:` or `|`, as in Prettier.
- **Shell:** the branches of a `case` stay at the level of the `case`.
- **C and C++:** a comment after code is placed by the code around it, and the members after a constructor's `:` stay aligned with the first.
- **Rust:** short calls, arrays, chains and struct literals stay on one line up to a smaller width, such as 60 columns for a call. Like rustfmt, xfmt raises these with a `line-width` above 100 and keeps them below it.
- **Python:** a `from` import with a comment never gets wider than 88 columns when xfmt sorts imports.

Changing `indent-width` moves nearly every line of a repository, so do it in a commit of its own. A Python file with `# fmt: off` inside a block that would have to move stays unformatted, and xfmt says so.

## Settings for a language

A `[language.NAME]` table changes settings for every file of that language:

```toml
line-width = 100

[language.python]
line-width = 88
limits = { file-lines = 800 }

[language.python.allow]
comment = "The data team explains formulas in comments."
function-length = "Notebooks become scripts with one long function."

[language.typescript]
indent-width = 4

[language.css]
format = false
```

| Key | What it does |
|---|---|
| `allow` | Turns off rules for the language, along with their automatic fixes. Each rule has the reason as its value. |
| `limits` | Any key of [`[limits]`](#limits) |
| `indent-width`, `line-width` | [Indentation and line width](#indentation-and-line-width). Go has neither. |
| `format` | `false` leaves [formatting to another tool](#lint-without-formatting) |

The names are `c`, `cpp`, `csharp`, `css`, `dockerfile`, `go`, `hcl`, `html`, `java`, `json`, `kotlin`, `lua`, `luau`, `protobuf`, `python`, `rust`, `shell`, `sql`, `svelte`, `swift`, `terraform`, `toml`, `typescript`, `vue`, `yaml`, `zig` and `zsh`. `typescript` also covers JavaScript, TSX and JSX. A Svelte or Vue component goes by its own name, scripts included.

A setting for a language comes before the general one, and [one for its path](#settings-for-some-paths) before both.

## Settings for some paths

Each `[[override]]` changes settings for the files that its `paths` match, in `.gitignore` syntax from the root of the repository:

```toml
line-width = 100

[[override]]
paths = ["/legacy/"]
line-width = 120
limits = { file-lines = 2000, nesting = 6 }

[[override]]
paths = ["/legacy/reports/**"]
limits = { file-lines = 5000 }
```

It takes `indent-width`, `line-width`, any key of [`[limits]`](#limits), and [`format`](#lint-without-formatting). Every other setting holds for the whole repository.

If several match a file, the later one wins, key by key. A file in `legacy/reports` may have 5000 lines here, and keeps the line width and nesting of `legacy`. `/legacy/` means the folder at the root, and `legacy/` every folder of that name.

## Lint without formatting

If another formatter owns some files, such as Prettier, turn formatting off for them. All other rules stay on:

```toml
[[override]]
paths = ["/web/"]
format = false
```

xfmt then never writes these files:

- It leaves whitespace and line endings alone, and `--check` doesn't report them.
- It doesn't fix findings by itself. It reports the ones it would have [fixed](fix-differences.md), and you fix them.
- It doesn't report `unsorted-imports`, since the order of imports is up to the other formatter.
- Formatting in an editor does nothing.

To turn off linting too, [exclude](#exclude-files) the files.

## Exclude files

`exclude` lists files that xfmt neither formats nor lints, in `.gitignore` syntax. It already [leaves many files alone](command-line.md#files-xfmt-leaves-alone).

## Allow a rule

Each `[[allow]]` turns off one rule for some paths, along with its automatic fix. All three keys are required. The paths use `.gitignore` syntax too. The rule can also be one of [your own checks](custom-checks.md).

To turn a rule off everywhere, allow it for all paths:

```toml
[[allow]]
rule = "file-length"
paths = ["**"]
reason = "We split files by feature, not by size."
```

There is no comment that silences a rule on one line, because an agent would use it. An exception is made where a reviewer sees it.

## Add your own checks

Each `[[check]]` is a rule of your own: code or an import that must not appear, or a script that has to pass.

```toml
[[check]]
name = "no-print"
message = "Use the logger, so the output has a level."
paths = ["/src/**/*.py"]
forbid = "print(...)"
bad = "print(user)"
good = "log.info(user)"
```

[Custom checks](custom-checks.md) explains all of it.

## Keep layers apart

A `[[layer]]` says what some files may import. xfmt follows the imports from file to file, so a helper in between doesn't hide anything:

```toml
[[layer]]
name = "core"
message = "Pass the data in, and do the I/O in the caller."
paths = ["/src/core/"]
may-import = ["/src/shared/"]
never-import = ["/src/web/", "requests"]

[[layer]]
name = "payments"
message = "Call the functions in src/billing instead."
paths = ["/src/billing/", "/tests/"]
owns = ["stripe"]
```

```console
$ xfmt .
src/core/total.py:3:6 core: This leads to `requests` through `src/shared/rates.py`, then `src/shared/http.py`. Pass the data in, and do the I/O in the caller.
src/web/cart.py:1:8 payments: This imports `stripe`. Call the functions in src/billing instead.
```

Every layer needs a `name`, a `message` that says what to do instead, and `paths` in `.gitignore` syntax. An entry with `!` leaves files out, such as `"!*_test.go"`. Then choose at least one of these:

| Key | Use it for | Looks at |
|---|---|---|
| `may-import` | "`core` uses only `shared`": the folders of the repository that these files may import, besides their own. `[]` means none. Packages from outside stay allowed. | Their own imports |
| `never-import` | "`core` never touches the network": folders and packages that these files must not reach | Their own imports, and those of every file that they lead to |
| `owns` | "Only `billing` talks to Stripe": folders and packages that no other file may import. Others may import the layer itself. | The imports of all other files |

**A folder or file** starts with `/`, which is the root of the repository. **A package** is written as the code imports it, such as `requests`, `@acme/ui`, `k8s.io/client-go`, `net/http` or `std::fs`, and covers everything below it. Put `!` in front of an exception, after the entry that it narrows: `["net", "!net/url"]`.

To keep a folder private, let it own itself. No file outside `prototypes` may import this one:

```toml
[[layer]]
name = "prototypes"
message = "Copy what you need out of the prototype."
paths = ["/src/prototypes/"]
owns = ["/src/prototypes/"]
```

Layers work in Python, TypeScript, JavaScript, Svelte, Vue, Go and Rust. What counts as an import:

- **An import inside a function** counts, because it runs. An import of types doesn't, such as `import type` or one below `if TYPE_CHECKING:`.
- **A file that passes a name on**, such as `index.ts` or `__init__.py`, leads only to where that name comes from.
- **In Go**, an import leads to all files of the package but its tests.
- **In Rust**, paths such as `crate::web::page()` count as well as `use`. Code below `#[cfg(test)]` doesn't, and neither does the `mod` that declares a module. The names of other crates come from the `Cargo.toml` files in the repository.
- **Outside packages** are not read, so a chain ends at the first one.

The name works like the one of a [custom check](custom-checks.md): in `[[allow]]`, `--only` and `--skip`. A run on some files checks those files, [chains included](ci.md#what-the-hook-leaves-to-ci). A folder that isn't there any more is a `stale-setting`.

### Import cycles

`no-import-cycles = true` reports files that import each other in a circle, in Python, TypeScript, JavaScript, Svelte and Vue. The finding names every file on the way. Only imports that run while the files start count, so an import of types or inside a function breaks the circle.

It is off by default, because most circles do no harm. Libraries such as Flask, Zod and Hono have some, and so do the components of shadcn, which import their own `index.ts`.

## Types for every function

`require-types = true` reports a function in Python that has a parameter without a type, or that returns a value without `->`, and a function that a TypeScript file exports without saying what it returns:

```console
$ xfmt .
src/cart.py:4:5 missing-types: `total` has no types for: `prices`, what it returns. Add them, so that a type checker can check every call.
src/cart.ts:4:17 missing-types: Other files use this function, and nothing says what it returns. Add the type after the parameters: `function load(): Config {`.
```

- **In Python**, a function that returns nothing needs no `-> None`. `self` and `cls`, and lambdas, are left out.
- **In TypeScript**, functions with a type on the variable, components in `.tsx` files, and routes of SvelteKit such as `+server.ts` are left out.

Tests are left out too. It is off by default, because a Python project without types would get a finding for nearly every function, and TypeScript works the type out by itself. xfmt only sees whether a type is there. Whether it is right is up to a type checker.

## Notice weaker checks

An agent that can't fix a failing test may delete it, skip it, or raise a limit. This reports it:

```toml
no-weakened-checks = true
```

```console
$ xfmt .
tests/test_cart.py:1:1 weakened-check: The test `test_total_of_two` is gone. Undo it, or put `Weakened-check: tests/test_cart.py REASON` in a commit message.
tests/test_user.py:14:5 weakened-check: The test `test_login` lost 2 checks. Undo it, or put `Weakened-check: tests/test_user.py REASON` in a commit message.
xfmt.toml:9:1 weakened-check: `limits.file-lines` went from 500 to 900. Undo it, or put `Weakened-check: xfmt.toml REASON` in a commit message.
```

xfmt compares your files with the commit where the branch starts, and reports:

- **Tests that are gone**, are skipped now, or have fewer checks than before. It reads pytest, unittest, Vitest, Jest, Bun, `go test`, Rust, XCTest, Swift Testing and [xpt](https://github.com/Harville-Labs/xpt).
- **Settings of xfmt that let more through**: a new `[[allow]]`, `exclude` or exception, a higher limit, or a `[[check]]` or `[[layer]]` that is gone or covers less. In a subfolder, a new `xfmt.toml` counts too, and so does an exception that moved there from the root.
- **Settings of other checkers that let more through**, in `tsconfig.json`, `biome.json`, `pyproject.toml` (mypy, Pyright, ty, Ruff and coverage), `pyrightconfig.json`, `ty.toml`, `ruff.toml`, `clippy.toml`, and the lints in `Cargo.toml`.

It stays silent if a test got another name, moved, was split, or became part of a parametrized one, and if the code that it tested is gone too. A skip with a condition, such as `skipif`, is fine as well.

**If the change is meant**, say so in the message of any commit of the branch. The line names the file or a folder, and needs a reason:

```text
test: drop the tests of the old export

Weakened-check: tests/export/ The new exporter has its own tests.
```

The reason stays with the change and doesn't cover the next one, as an entry in `xfmt.toml` would. xfmt can't tell whether it is a good reason, so read these lines in review.

**The start of the branch** is the commit that it shares with the target of the pull request in GitHub Actions and GitLab CI, and elsewhere with the default branch: `origin/HEAD`, `origin/main`, `origin/master`, `main` or `master`. `--base` names another one, and turns the rule on without the setting. If there is none, xfmt says so on standard error and goes on. In CI, [fetch the history](ci.md#weaker-checks).

It is off by default, because it needs Git and a history, and because some changes that it reports are right. A rewritten test that shares little with the old one looks like a deleted test. It doesn't look at CI workflows, at settings in JavaScript or TypeScript files, or at a check whose expected value changed.

## What xfmt can't see

`dead-code` and `undeclared-package` know only the repository. If something outside it matters, say so:

```toml
used-elsewhere = ["render_widget", "/plugins/"]
provided-packages = ["acme_sdk", "@acme/sdk"]
```

- **`used-elsewhere`** lists code that something else calls, such as a plugin host. An entry is the name of a function, class, type or constant, or a path in `.gitignore` syntax. A path has a `/`, `*` or `.` in it, and also turns off `unused-file`.
- **`provided-packages`** lists packages that the project doesn't declare because something else installs them, such as a base image. Write them as the code imports them.

xfmt already knows [many of these cases](rules.md#across-files), so fix the code first. A run on the whole repository reports an entry that matches nothing any more as `stale-setting`.

## Describe the design system

xfmt finds Tailwind and shadcn's components [by itself](rules.md#tailwind-and-design-systems). If your design system is somewhere else, or something outside the repository declares classes, say so:

```toml
[design]
components = ["/src/parts/", "@acme/ui"]
classes = ["prose", "legal-*"]
```

- **`components`** lists folders and packages whose components keep their look. A folder starts with `/`, which is the root of the repository. A package is written as the code imports it.
- **`classes`** lists classes that `unknown-class` and `dynamic-class` leave alone. `*` at the end stands for any ending.

All three rules need Tailwind 4 in the same package.

## Limits

| Key in `[limits]` | Default | Rule |
|---|---|---|
| `file-lines` | 500 | `file-length` |
| `component-lines` | None | `file-length` |
| `nesting` | 4 | `nesting` |
| `function-lines` | 100 | `function-length` |
| `parameters` | 7 | `parameter-count` |

`file-lines` counts only the scripts of a Svelte or Vue component. Set `component-lines` to limit the whole file, with its markup and styles.

`function-lines` counts the lines that start a statement. Blank lines, comments, the entries of a list, the arguments of a call and markup don't count, and a function with its own name doesn't count towards the one around it.

`parameters` leaves out `self`. In Python it also leaves out parameters that have a default or can only be passed by name, and functions that a framework calls, such as those below `@app.command()`.

## Line endings

`line-endings` is `"lf"` or `"crlf"`. Without it, xfmt counts the files of the project and gives every file the ending that most of them have. A tie means LF.

- Shell scripts and Go always get LF. A carriage return breaks a script, and gofmt writes nothing else.
- In languages where a line break inside a string reaches the program, such as SQL, a file with such a string keeps its endings.
- In an editor, a file keeps the endings it has. The next run changes them.

Set it in a large repository. Otherwise a run on a few files, such as a commit hook, has to count the whole project first.

## Keep safety comments

The `comment` rule reports `// SAFETY:` comments like any other. With `safety-comments = true`, they may stay directly above `unsafe` Rust code. Anywhere else, they are still reported.

## Pin by hash

The `unpinned-version` rule accepts a version, such as `actions/checkout@v7` or `node:24`. Its owner can still move that tag to other code. With `pin-by-hash = true`, GitHub Actions need a full commit hash, and images in workflows and Dockerfiles, those in `COPY --from` and `RUN --mount` too, need a digest:

```yaml
- uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1  # v7.0.1
```

A variable in the name of an image, such as `FROM node:${VERSION}`, is a finding too, because it hides what gets pulled. It is fine if it chooses between stages of the same file, or if its `ARG` has a default with a digest.

Renovate and Dependabot can update both.

## What you can't change

| Fixed | Value |
|---|---|
| Indentation character | Spaces. There is no setting for tabs. Go alone has them, as gofmt writes them. |
| How much a finding counts | Every finding fails the run. There are no warnings, and no comment silences one line. |
| Everything else about the layout, such as quotes, trailing commas and where a line breaks | One style for each language |

The layout pages, such as [the one for Python](python-differences.md), show where the result differs from the formatter you use now.
