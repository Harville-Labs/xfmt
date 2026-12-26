# Replace your tools

Use one formatter per language. Two will keep undoing each other's layout, so remove the old one from your editor, hooks and CI when you add xfmt. Tools that do what xfmt can't, such as type checkers, become [a check](custom-checks.md#run-a-command) in `xfmt.toml`. Then `xfmt .` runs them too, and there is one command and one list of findings.

| Tool | Replace it? |
|---|---|
| Black, `ruff format`, Prettier, Biome's formatter, rustfmt, clang-format, gofmt, swift-format, StyLua, yamlfmt, Taplo | Yes, for [the languages that xfmt formats](languages.md) |
| yamllint | Yes |
| Stylelint with its recommended rules | Mostly. See below. |
| Flake8, `ruff check` with its default rules | Mostly. See below. |
| golangci-lint | Mostly. See below. |
| `ruff check` with many more rules, ESLint with plugins, clang-tidy | Only if you don't need the rules that xfmt lacks |
| ShellCheck | Mostly. [Compare what xfmt finds](rules.md). |
| Knip, Vulture, deptry, jscpd | Mostly. [Compare what xfmt finds](rules.md#across-files). |
| ty, mypy, Pyright, `tsc`, Clippy, `go vet`, cargo-deny | No. They know types or dependencies, and xfmt doesn't, but it can [run them for you](custom-checks.md#run-a-command). |
| SwiftLint, `swift-format lint` | Partly. See below. |
| Selene | Mostly. See below. |

## Keep the layout you have

xfmt reads no other formatter's settings. To change as few lines as possible, copy two of them into [`xfmt.toml`](configuration.md#indentation-and-line-width):

| Formatter | `line-width` | `indent-width` |
|---|---|---|
| Black | `line-length`, 88 by default | Always 4 |
| `ruff format` | `line-length`, 88 | `indent-width`, 4 |
| Prettier | `printWidth`, 80 | `tabWidth`, 2 |
| Biome | `lineWidth`, 80 | `indentWidth`, 2 |
| rustfmt | `max_width`, 100 | `tab_spaces`, 4 |
| clang-format | `ColumnLimit`, 80 in most styles | `IndentWidth`, 2 in most styles |
| swift-format | `lineLength`, 100 | `indentation`, 2 |
| StyLua | `column_width`, 120 | `indent_width`, 4 |
| Taplo | `column_width`, 80 | `indent_string`, two spaces |

Each setting covers the whole repository, apart from Go, which always looks as gofmt writes it. Leave out `indent-width` if your languages differ in the usual way, such as 4 in Python and 2 in TypeScript. If your formatter uses tabs, as Biome does by default, every indented line changes once.

## Ruff

xfmt covers most of the mistakes that Ruff reports by default, and some that it doesn't, such as leaked keys and comments that restate the code. It lacks these:

| Ruff's rules | What xfmt doesn't report |
|---|---|
| On by default | `type(a) == type(b)` (`E721`), `f = lambda: ...` (`E731`), names like `l` (`E741`), late imports (`E402`) |
| `B`, likely bugs | A call as a default (`B008`), `raise` without `from` (`B904`), `zip` without `strict` (`B905`), `assert False` (`B011`), unused loop variables (`B007`) |
| `UP`, newer syntax | Everything, such as `Optional[int]` instead of `int \| None` |
| `SIM`, simpler code | Nearly everything |
| `RUF` | Nearly everything, such as a mutable class attribute (`RUF012`) and an implicit `Optional` (`RUF013`) |
| Naming, docstrings, complexity and framework rules | Everything |

If your project selects those, keep `ruff check` and drop `ruff format`. If it uses Ruff's defaults, xfmt with a type checker is enough for most projects.

A `# noqa` comment is a finding in xfmt, because it silences a tool instead of fixing the code. If you keep Ruff, move its exceptions to `per-file-ignores`.

## SwiftLint and swift-format

xfmt covers the SwiftLint rules that find crashes, lost errors and dead conditions: `force_unwrapping`, `force_try`, `force_cast`, `weak_delegate`, `unhandled_throwing_task`, `identical_operands`, `duplicate_conditions`, `first_where`, `last_where`, `contains_over_filter_is_empty` and `empty_xctest_method`. It also sorts imports and limits [the length of files and functions](configuration.md). It lacks these:

| Rules | What xfmt doesn't report |
|---|---|
| SwiftLint, on by default | Names, large tuples, the length of types, complexity, `for` with a single `if`, unused parameters of closures, `= nil`, Objective-C attributes that say nothing |
| SwiftLint, opt-in | Most of it, such as `unused_parameter`, `async_without_await`, `empty_count`, `implicitly_unwrapped_optional` and `unowned_variable_capture` |
| `swift-format lint` | Names, `;`, parentheses around a condition, block comments, `var a = 1, b = 2`, `Array<Int>` instead of `[Int]`, a type that adds a protocol it doesn't own |

If your project selects those, keep SwiftLint as [a check](custom-checks.md#run-a-command) and drop `swift-format`. A `// swiftlint:disable` comment is a finding in xfmt, because it silences a tool instead of fixing the code.

## StyLua and Selene

xfmt [formats Luau](luau-differences.md) and reports most of the mistakes that Selene finds: names that nothing uses or declares, globals by accident, keys set twice, empty and repeated branches, formats that get the wrong number of values, and the old `wait`, `spawn` and `delay`. It doesn't know the functions of Roblox, so it lacks these:

| Selene's rules | What xfmt doesn't report |
|---|---|
| `incorrect_standard_library_use`, `mismatched_arg_count` | A call with the wrong number or type of arguments. `luau-analyze` and `luau-lsp` find these. |
| `roblox_*` | `Color3.new(255, 0, 0)` and the like |
| `shadowing`, `multiple_statements`, `global_usage`, `manual_table_clone` | Everything |

xfmt doesn't read `selene.toml`. It keeps comments such as `-- selene: allow(...)`, which do nothing once Selene is gone. Delete them.

## yamllint and yamlfmt

xfmt fixes most of what yamllint's default rules report, such as indentation, brackets, blank lines and spaces before comments. It reports duplicate keys, unknown aliases and ambiguous booleans.

It leaves out three defaults on purpose. A missing `---` and a `True` mean the same everywhere. A line that is still too long after formatting is usually one long string.

xfmt doesn't read `.yamllint`. Copy files that it ignores into [`exclude`](configuration.md#exclude-files).

## golangci-lint

xfmt reports many of the mistakes that golangci-lint finds by default, and some that it finds only with extra linters, such as commands and queries built from values. It knows no types, so it lacks these:

| On by default | What xfmt doesn't report |
|---|---|
| `errcheck` | Ignored errors of other modules, apart from [the ones that lose data or crash](rules.md#go), and of methods whose receiver has no clear type |
| `govet` | What needs types, such as a wrong type for `%d` or a lock copied from another file. `go test` runs the most important of these checks. |
| `unused` | Struct fields that nothing reads if [xfmt can't be sure](rules.md#across-files), and functions that nothing calls outside `main` and `internal` packages |
| `staticcheck` | What needs types, such as a function that is deprecated |

`go vet` covers some of these. Run it as [a check](custom-checks.md).

## Stylelint

xfmt reports duplicate properties, properties that a shorthand overrides, empty rules, and unknown properties, units and hex colors. Stylelint's recommended rules also check selectors, functions, media queries and the grammar of values, and report a selector that is used twice. xfmt leaves that last one out on purpose, because most such pairs are written that way to keep groups of declarations apart.
