# Rules

Every rule is on unless its line names a setting, and each finding says how to fix the code. To turn a rule off for some paths, [allow it](configuration.md#allow-a-rule). Rules marked with ✓ have an [automatic fix](fix-differences.md), at least in some cases.

"TypeScript" also means JavaScript, TSX and JSX, and the scripts in Svelte and Vue files. "All" means every language that xfmt [lints](languages.md).

## Agent shortcuts

| Rule | Languages | What it reports |
|---|---|---|
| `comment` | All | A comment that isn't a license, a doc comment, a link to an issue or RFC, or written for another tool, such as `# renovate:`, `# pragma: no cover`, the `--!strict`, `-- stylua:` and `-- selene:` of Luau, Flux's `# {"$imagepolicy": ...}`, the `# v4.2.0` after a pinned action, or the `<!--[if mso]>` blocks that Outlook reads. [YAML files](#comments-inside-yaml) can hold comments of other languages too |
| `suppression` | All | A comment that silences a linter or type checker, such as `# noqa` or `@ts-ignore`. In Rust, also `#[allow(dead_code)]` and the like [without a reason](#suppression-in-rust). In C and C++, also `#pragma GCC diagnostic ignored` without a `push` before it. In Python, also `warnings.filterwarnings("ignore")` without a category, a message or a module, outside tests |
| `file-length` | All but YAML, TOML, JSON, HTML and XML | A file with more than 500 lines |
| `nesting` | All code languages | More than four levels of nested blocks |
| `function-length` | All code languages but shell | A function with more than 100 lines of code. Tests, and the parts of a list, a call or markup, don't count. |
| `parameter-count` | All code languages but shell | A function with more than seven parameters |
| `swallowed-error` | Python, TypeScript, C++, Go, Java, Kotlin, C#, Swift, Luau | An error that is caught and dropped. In Python, Java, Kotlin and C#, also any error in a longer `try` that is replaced by an empty value such as `None` or `[]`, with no log and no comment. In Swift, also `try? save()` on a line of its own, unless it cleans up, and a `Task` whose error nobody can see In Luau, `pcall(...)` on a line of its own, unless it only cleans up or a comment says why. |
| `hidden-failure` | Python, TypeScript, Java, Kotlin, C#, Swift | Any error that is logged as an error and then replaced by an empty value such as `[]`, so that the caller takes a failure for an answer. `None` or `null` counts when the function also returns it for another reason. A comment that explains it, or a name such as `safe_load`, keeps it silent |
| `broad-catch` | Python | `except:` without the name of an error, and `except Exception` or `except BaseException` [that goes on as if it had expected the error](#broad-handlers) |
| `unsafe-assert` | Python, C, C++ | In Python, `assert` outside tests, because `python -O` removes it. This includes one that only tells a type checker what a value is, since an `if` with a `raise` does that too. In C and C++, only an `assert` that changes something, such as `assert(n++ < 4)`, which a release build with `NDEBUG` leaves out |
| `ignored-failure` | Shell, GitHub Actions, GitLab CI, Dockerfiles, `package.json` | A test, linter, build or install [whose failure is dropped](#ignored-failures), as in `npm test \|\| true` |
| `lost-cause` | Python, TypeScript, Rust, C++, Go, Java, Kotlin, C#, Swift | An error that takes the place of another one and [says nothing about it](#lost-causes). In Python, a new error raised in an `except` without `from error` or `from None`, unless it ends the program, such as `SystemExit` or `typer.Exit`. In TypeScript, a new error in a `catch` without `{ cause: error }` |
| `unchecked-process` | Python, TypeScript, Rust, Go, Swift | A command whose exit status nobody reads: `subprocess.run(...)` without `check=` when nothing looks at its `returncode`, `Command::new("git").status()?;`, `cmd.Run()` on a line of its own, or `waitUntilExit()` without `terminationStatus`. In Rust, also `output.stdout` without a look at `output.status`. In TypeScript, `spawn` or `spawnSync` from Node.js or Bun, unless the program is `detached`, stopped later with `kill()`, or handed on |
| `unchecked-response` | TypeScript | `await (await fetch(url)).json()`, or another response that is read before anything looks at `ok` or `status`, so the page of an error is taken for the data. A response that is handed on is fine |
| `missing-types` | Python, TypeScript | If [`require-types`](configuration.md#types-for-every-function) is set, a function in Python without types for its parameters or its result, and an exported function in TypeScript that doesn't say what it returns |
| `placeholder` | TypeScript, Rust, C++, Go, Java, Kotlin, C#, Swift | `todo!()`, or an error that says "not implemented" |
| `debug` | Python, TypeScript, Rust, Go, Swift | `breakpoint()`, `console.log`, `debugger`, `dbg!`, `println(...)` in Go, or `debugPrint(...)` and `dump(...)` in Swift |
| `skipped-test` | Python, TypeScript, Rust, Go, Swift, Luau | A test that is always skipped, `t.Skip()` without a reason in Go, `.disabled()` or `throw XCTSkip()` without one in Swift, or `it.only`. In Luau, also `it.skip`, `itSKIP`, `xit` and `itFOCUS`. |
| `empty-test` | Python, TypeScript, Swift, Luau | A test that can't fail: it does nothing, only prints its result, only checks in a `catch` that may never run, or doesn't await its `expect(...).rejects` |
| `missing-assertion` | Python, TypeScript, Rust, Go, Swift | A test that runs code and checks nothing about it. A test that calls a helper which may check is left alone, and so is one whose name or comment says that it only has to finish, such as `exports_without_error` |
| `constant-assertion` | Python, TypeScript, Rust, C++, Swift | An assertion that is always true, such as `assert True`, `expect(1).toBe(1)` or `len(a) >= 0` |
| `untyped-escape` | Python, TypeScript, Luau | `any`, `as unknown as`, or outside data that only claims a type, such as `JSON.parse(text) as User`. In Python, `cast(Any, ...)`. In Luau, only a cast, as in `a :: any` |
| `fixed-wait` | Python, TypeScript, Rust, Go, Swift | A test that waits a fixed time, such as `sleep(1)`, and then checks a result. A test about time, a loop that polls, and a wait that shows that nothing happens are fine |
| `test-only-branch` | Python, TypeScript, Rust, Go, Swift | Code outside tests that asks whether a test runs it, such as `process.env.NODE_ENV === "test"`, `cfg!(test)` or `testing.Testing()` |
| `patched-module` | Python | A function of an imported module that is replaced outside tests, such as `json.dumps = my_dumps` |
| `import-path` | Python | A package that adds its own folders to `sys.path` |
| `endless-retry` | Python, TypeScript | A loop without a limit that catches an error and tries again at once |
| `duplicate-version` | Python, TypeScript | `total_v2` or `total_old` next to `total`, or `old_total = new_total`. Libraries, tests and functions with a decorator are exempt. Needs a check of the whole repository |
| `guessed-attribute` | Python | Three or more `getattr(user, "name", None) or getattr(user, "title", None)` on one object |
| `scattered-environment` | Python, TypeScript, Rust, Go, Swift | An environment variable that is read outside a config or settings module, a script, a test or Cargo's `build.rs` |
| `merge-conflict` | All | Markers that a merge left behind |

### Broad handlers

In Python, `broad-catch` reports `except Exception` and `except BaseException`, also in a tuple, unless the handler does one of these:

- **It raises**, the same error or another one, at least in one of its branches.
- **It ends the program or the test,** with `sys.exit(...)`, `pytest.fail(...)` or the like.
- **It hands the error on,** with `future.set_exception(...)`.
- **It keeps a service running.** The `try` is inside `while True:` or `while not stop.is_set():`, and the handler logs the traceback, with `logger.exception(...)` or `exc_info=True`.

Logging alone is not enough anywhere else. A handler that `swallowed-error` or `hidden-failure` already reports isn't reported again. If a file is such a boundary for another reason, such as a plugin host, [allow the rule](configuration.md#allow-a-rule) there.

### Suppression in Rust

`suppression` reports `#[allow(...)]` and `#[expect(...)]` for lints about mistakes, such as `unused_must_use`, `static_mut_refs` and `warnings`, and about code that nothing uses, such as `dead_code` and `unused_imports`. With a reason it stays silent: `#[allow(dead_code, reason = "only Windows uses it")]`.

Lints about style, tests, macros, bindings to other languages, and files that say where they were copied from are left alone. So is code that nothing uses if another build may use it, because the crate has `[features]` or the file has a `cfg`.

### Comments inside YAML

A `|` block in a YAML file is often a script or a whole file. `comment` and `suppression` read its comments too when it is:

- `run` in GitHub Actions
- `script`, `before_script`, `after_script`, or a shared list of commands in GitLab CI, also `script` in a step of `run`
- the text after `sh -c`, `bash -c` or `python3 -c` in a Kubernetes manifest or a Compose file
- a file in a `ConfigMap`, whose key ends in a file name that xfmt knows, such as `run.sh: |` or `app.yaml: |`
- any text that starts with a `#!` line for a shell or Python

Other blocks, such as a `description`, are left alone.

### Ignored failures

`ignored-failure` reports, for a command that tests, lints, builds or installs:

- `|| true`, `|| :` or `|| exit 0` after it, unless something else reads its output
- `set +e` before it, if nothing reads `$?`
- `continue-on-error: true` on its step, if nothing reads the step's `outcome`

It also reports `git commit --no-verify`, `npm install --force` and `--legacy-peer-deps`, `pip install --break-system-packages` outside a Dockerfile, `--exit-zero`, and `--passWithNoTests`. Commands that may well fail, such as `grep`, `rm` and `docker rm`, are left alone.

### Lost causes

`lost-cause` reports:

- In Go, `fmt.Errorf("read: %v", err)`, which copies the text of an error but not the error. Write `%w`, or `err.Error()` if callers must not depend on it. Also `if err != nil { return errors.New("read failed") }` after a call to a file, a server, a program or a JSON decoder.
- In Rust, `.map_err(|_| ...)` on the error of a file, a socket, a command, or a parser such as `serde_json`. Errors that only say yes or no, such as those of `parse`, `try_into` and cryptography, are left out.
- In Swift, a `catch` for every error that throws its own and never mentions `error`, unless it only opens or signs something.
- In Java, Kotlin, C# and C++, a `catch` that throws a new exception without the caught one. In C++, `e.what()` in the message is enough.
- In TypeScript, a new error in a `catch` or `.catch(...)` without the old one as its `cause`.

In TypeScript, it leaves these alone, because nothing is lost:

- an error that gets the whole old one, as in `new LoginError(error)`, or its `stack`
- a `catch` that asks which error it has, as in `if (error instanceof NotFound)`, or that logs or reports it
- a `try` that only reads a text, such as `JSON.parse(text)` or `new URL(text)`, where the new error says all there is
- tests

## Security

| Rule | Languages | What it reports |
|---|---|---|
| `shell-injection` | Python, TypeScript, Rust, C, C++, Go, GitHub Actions | A shell command built from a value. In Python, any command that isn't written in the code, also `subprocess.run(command, shell=True)`. In TypeScript, also a value among the arguments of a call with `shell: true`. In a workflow, `${{ github.event.issue.title }}` or other text that anyone can write, inside `run` or `script` |
| `sql-injection` | Python, TypeScript, Rust, Go | A value put into the text of a query |
| `dynamic-code` | Python, TypeScript, shell, Luau | `eval`, `exec` or `new Function` on text that isn't fixed. In shell, `eval "$command"`, unless the script wrote the text itself, or a program such as `ssh-agent` did. In Luau, `loadstring` |
| `unsafe-load` | Python | A loader that can run code from the file, such as `yaml.load`, `torch.load` with `weights_only=False`, or `pickle`, `dill` and `marshal`. A file that also saves with the same module may load what it wrote, but not data from the network. `shelve.open(path, "r")` counts too, because it only reads |
| `unverified-tls` | Python, TypeScript, Rust, C, C++, Go | A connection that doesn't check the certificate |
| `raw-html` | TypeScript, Svelte, Vue | A name, a message or other text put into a page as HTML, with `innerHTML`, `{@html ...}` or `v-html`. A value that is called `html`, `svg` or the like, or that was cleaned, is fine |
| `secret` | All | A private key, or a key for AWS, GitHub, Anthropic, OpenAI, Slack or Stripe. In a Dockerfile, also a password, token or key in `ENV` or `ARG`, which stays in the image. In Terraform, also one written into a setting or the default of a variable. The message never shows it. |
| `predictable-file` | Python, C, C++, Go | A temporary file with a name that others can guess |
| `weak-random` | Python, TypeScript, Go, Rust, C, C++ | A password or token made with a predictable generator, such as `math/rand`, `fastrand`, `rand()` or `std::mt19937`. In Python, also one that a function such as `make_password` returns. In TypeScript, also in a function that is called `generateToken` or the like |
| `weak-hash` | Python, TypeScript, Go, Rust, C, C++, Swift | MD5 or SHA-1 of a password, a token or another secret, or as a signature. It goes by the names. A checksum, a cache key, an HMAC, `usedforsecurity=False` and a question to Have I Been Pwned are fine |
| `unsafe-extract` | Python, Go | In Python, `extractall` or `extract` on a tar file without `filter=`, unless the project needs [Python 3.14](#the-version-of-python) or newer. In Go, the name of an entry in a tar or zip archive that becomes a path without a check such as `filepath.IsLocal`, or `os.Root` |

All of these but `secret` skip tests, examples and benchmarks.

## Across files

These rules compare the files of a repository with each other.

| Rule | Languages | What it reports | Runs on [named files](ci.md#what-the-hook-leaves-to-ci) |
|---|---|---|---|
| `copied-code` | All code languages with functions | A function that does the same as another one, even if its variables have other names. The finding names the other place. | Compares the named files only |
| `missing-module` | Python, TypeScript | An import of a file in the project that isn't there | Yes |
| `missing-export` | Python, TypeScript | An import of a name that the other file doesn't have | Yes |
| `undeclared-package` | Python, TypeScript | An import of a package that isn't in `package.json`, or in `pyproject.toml` or `requirements.txt` | Yes |
| `dead-code` | Python, TypeScript, Go, Rust | A function, class, type or constant that nothing in the repository uses, and a field of a Go struct that nothing in its package reads | No |
| `unused-file` | TypeScript, Svelte, Vue | A module or component that nothing imports | No |
| `stale-setting` | `xfmt.toml` | An entry in [`used-elsewhere` or `provided-packages`](configuration.md#what-xfmt-cant-see) that matches nothing any more, a folder in a [layer](configuration.md#keep-layers-apart) that isn't there, or a [custom check](custom-checks.md) whose `paths` match no file | No |
| `import-cycle` | Python, TypeScript, Svelte, Vue | Files that import each other in a circle, if [`no-import-cycles`](configuration.md#import-cycles) is set | Yes, among the named files and those that they import |
| `weakened-check` | Tests, `xfmt.toml`, and the settings of type checkers and linters | A test that is gone, skipped, or has fewer checks than where the branch starts, or a setting that lets more through, if [`no-weakened-checks`](configuration.md#notice-weaker-checks) is set | No |

Each of them leaves alone what it can't be sure of.

- **`copied-code`** needs at least three statements or 40 words and symbols, and 60 for a method. It skips tests, constructors, generated code, and folders such as `examples` and `testdata`. It doesn't find a copy with a changed line, or copied code that isn't a whole function.
- **`missing-module` and `missing-export`** skip files that Git ignores or that have a generated name, because a build may make them. In Python, they also skip an import inside `try`.
- **`undeclared-package`** knows workspaces, path aliases, `@types`, the packages that a lock file of Python lists, and import names that differ from the package, such as `yaml`. It reads only what is in the repository, so it can't tell a real package from an invented one with the same declaration.
- **`dead-code`** counts a name as used if any other code, template or configuration mentions it. Mentions in Markdown, CSS and SQL don't count. It skips the public names of a library, entry points such as `[project.scripts]`, and what a framework calls by its name or decorator. In Go, it covers only `main` and `internal` packages, and fields in lower case. It skips a field with a tag, and a struct that is converted, filled by the order of its fields, or in a package with cgo, `unsafe` or assembly. A field that only gets values counts if the struct is always behind a pointer and nothing compares or prints it whole. In Rust, it covers the `pub` items that the compiler can't judge, in crates with `publish = false`. A folder without `.git` or `xfmt.toml` may be part of something larger, so only private names count there.

## Files that build and deploy

| Rule | Files | What it reports |
|---|---|---|
| `untrusted-checkout` | GitHub Actions | A workflow on `pull_request_target` that checks out the code of the pull request, unless an `environment` has to approve it |
| `unpinned-version` | GitHub Actions, Dockerfiles, Kubernetes manifests, Terraform | An action named by a branch, such as `@main`, an image with `latest` or no tag, or a Terraform module without a version or a `?ref=`. [`pin-by-hash`](configuration.md#pin-by-hash) asks for a hash |
| `public-access` | Terraform for AWS | A port other than 80 and 443 that is open to the whole internet, or `publicly_accessible = true` |
| `unverified-download` | Dockerfiles, shell, GitHub Actions, GitLab CI, `package.json` | A download that runs before anything looked at it, such as `curl https://example.com/install.sh \| sh`. In Dockerfiles, also `ADD` of an address without a `--checksum` |
| `interactive-install` | Dockerfiles | `apt-get`, `yum` or `dnf` that would ask whether to go on, because it has no `-y` |
| `stale-package-list` | Dockerfiles | `apt-get update` in a `RUN` of its own, before an install. The build keeps the old list |
| `shell-entrypoint` | Dockerfiles | An `ENTRYPOINT` that a shell runs without need, so `CMD` is dropped and signals may not arrive |

An image from no known registry may be one you build yourself, so an `image` without a tag is only reported when it is a well-known one such as `python` or `node`.

Rules from the sections below cover these files too. In a Dockerfile:

- `undefined-name` reports a stage that `--from` can only have meant, but that comes later, has another number, or is one letter away. It also reports an `ARG` from above the first `FROM` that a stage reads without its own `ARG` line, and a variable in `FROM` that nothing sets.
- `redefinition` reports a second `CMD` or `ENTRYPOINT`, or a stage with the name of an earlier one.
- `useless-expression` reports a `RUN` that only changes its own shell, such as `RUN cd /app` or `RUN export A=1`.
- `invalid-value` reports a `CMD` or `ENTRYPOINT` that looks like a list but isn't valid JSON, such as `['a']`.

In Terraform:

- `undefined-name` reports a variable, local, module, resource or data source that no file in the folder sets.
- `redefinition` reports one that the folder sets twice.
- `unused-variable` reports a variable or local that nothing in the folder reads.

Terraform reads all `.tf` files of a folder together, so xfmt does too, even if you only check one. It leaves a folder alone if it has `.tf.json` or `.tofu` files, or a file that xfmt can't read.

## Mistakes in several languages

| Rule | Languages | What it reports |
|---|---|---|
| `unused-import` ✓ | Python, TypeScript | An import that nothing uses |
| `unsorted-imports` ✓ | Python, TypeScript, Swift | Imports out of order. In Swift, [the order of swift-format](swift-differences.md#imports) |
| `unused-variable` ✓ | Python, TypeScript, shell, Luau | A name that nothing reads, unless it starts with `_` |
| `unreachable` | Python, TypeScript, C, C++, Go, shell, Luau | Code after a `return`, `raise`, `break` and the like |
| `duplicate-case` | Python, TypeScript, Rust, C, C++, Go, shell, Swift, Luau | A condition or a `case` that an earlier branch already has |
| `constant-condition` | Python, TypeScript, Rust, C, C++, Go, Swift, Luau | Code that is switched off, as in `if false {`, `false && a`, `if (0)` or `#if 0`. In Python, also `if a == "b" or "c":` |
| `same-operands` | Python, TypeScript, Rust, C, C++, Go, Swift, Luau | `a and a`, or `a.b == a.b` |
| `identical-branches` | Rust, C, C++, Go, Swift, Luau | An `if` and its `else` that do the same |
| `single-iteration` | Rust, C, C++, Go | A loop that always stops in its first round |
| `duplicate-key` | Python, YAML, TOML, JSON, CSS, Luau | A key set twice in one place, a TOML table defined twice, or a CSS property set twice without being a fallback |
| `useless-expression` | Python, TypeScript, Go | A line that does nothing, such as `a == b` or `expect(a).toBeNull;`. In Go, a function of the standard library whose result is dropped, such as `strings.TrimSpace(name)` |
| `useless-catch` | Python, TypeScript | An `except` or `catch` that only raises the error again |
| `missing-raise` | Python, TypeScript | `ValueError("...")` or `new Error("...")` on its own |
| `missing-interpolation` | Python, TypeScript | `"no {name}"` in an error or a log line, without the `f` or the backticks |
| `nan-comparison` | Python, TypeScript, Go, Swift | A comparison with NaN, which is never equal to anything |
| `blocking-sleep` | Python, Rust | A `sleep` that blocks the thread in `async` code |
| `needless-bool` | TypeScript, Rust, C, C++, Go, Swift | `true` and `false` chosen by a condition that could be used itself |
| `collapsible-if` | TypeScript, Rust, C, C++, Swift | An `if` in an `if` or `else` that could be one |
| `empty-block` | TypeScript, C, C++, Go, CSS, Swift, Luau | An `if` with nothing in it, or with a `;` right after its condition. In CSS, a rule, `@media`, `@supports` or `@container` with nothing in it |
| `self-assignment` | Python, Go, Luau | `a = a` |
| `format-arguments` | Python, Go, shell, Luau | A text with more or fewer placeholders than values. In shell, a value inside the format of `printf`. |
| `strip-characters` | Python, Go | `a.lstrip("data:")` or `strings.TrimLeft(a, "data:")`, which removes any of those characters |
| `empty-format` | Rust, Go | `format!` or `fmt.Sprintf` without placeholders |
| `unwrap` | Rust, Swift | `unwrap()` outside tests. Locks and fixed text are exempt, and `expect("reason")` is fine. In Swift, `a!`, `try!` or `as!` outside tests and previews, except on values written in the source, as in `URL(string: "https://example.com")!`, on `baseAddress!`, and on cells from `dequeueReusableCell` |
| `filter-next` | Rust, Swift | `.filter(...).next()` instead of `.find(...)`. In Swift, `.filter { ... }` with `.first`, `.last` or `.isEmpty` instead of `.first(where:)`, `.last(where:)` or `.contains(where:)` |
| `missing-timeout` | Python, Go | `requests.get(...)` without a `timeout`, `http.Get(...)`, or an `http.Client` without a `Timeout`, which wait forever when the server doesn't answer |
| `missing-where` | SQL | An `UPDATE` or `DELETE` that changes every row, outside migrations, tests and seeds. `WHERE true` says that it is meant |
| `assignment-in-condition` | TypeScript, C, C++ | `if (a = b)` |

## Python

| Rule | What it reports |
|---|---|
| `undefined-name` | A name that is never defined |
| `undefined-export` | A name in `__all__` that doesn't exist |
| `redefinition` | A function, class or import that is replaced before anything uses it |
| `star-import` | `from a import *` |
| `mutable-default` | `def f(a=[])`, where every call shares the list |
| `singleton-comparison` | `a == None` or `a == True` |
| `literal-identity` | `a is "text"` |
| `negated-operator` ✓ | `not a in b` |
| `empty-f-string` ✓ | An f-string without placeholders |
| `tuple-condition` | `assert (a, "message")`, which is always true |
| `finally-exit` | A `return` in `finally`, which discards the error |
| `raise-not-implemented` | `raise NotImplemented` |
| `raised-text` | `raise "text"`, which fails with a `TypeError` |
| `dangling-task` | `asyncio.create_task(...)` whose result nothing keeps |
| `blocking-request` | `requests.get(...)` in an `async` function |
| `naive-utc` | `datetime.utcnow()`, which has no timezone |
| `broad-raises` | `pytest.raises(Exception)`, which passes on a typo |
| `loop-mutation` | `a.remove(b)` in a loop over `a`, which makes the loop skip items |
| `loop-closure` | A `lambda` stored in a loop that will only see the loop's last value |
| `unclosed-file` | `open(...).read()`, which never closes the file |
| `cached-method` | `@functools.lru_cache` or `@functools.cache` on a method, which keeps every object alive. Static methods, class methods and enums are fine |
| `loose-zip` | `zip(a, b)` without `strict=`, which drops the rest of the longer one. One argument and endless ones such as `itertools.count()` are fine. For `zip(a, a[1:])`, it suggests `itertools.pairwise` |
| `old-union` ✓ | `Optional[A]` or `Union[A, B]` in an annotation instead of `A \| None` or `A \| B` |

### The version of Python

Some rules depend on the oldest Python that the code runs on. xfmt reads it from `requires-python` in the nearest `pyproject.toml`, or in the metadata at the top of a script.

- **`loose-zip`** needs 3.10. It also reports if no version is given.
- **`old-union`** needs 3.10, a `.pyi` file, or `from __future__ import annotations`. With the import and an older Python, it stays silent if the file mentions a library that reads annotations while the program runs, such as Pydantic. It leaves out types in quotes, as in `Optional["A"]`, because `"A" | None` fails, and anything that may not be a class, such as `Optional[threading.Lock]`.
- **`unsafe-extract`** is silent from 3.14 on, where the safe filter is the default.

## TypeScript and JavaScript

| Rule | What it reports |
|---|---|
| `loose-equality` | `==` instead of `===`, except with `null` |
| `var` | `var` instead of `const` or `let` |
| `prefer-const` ✓ | A `let` that never changes |
| `unknown-type` | A `typeof` compared with a type that doesn't exist |
| `async-executor` | `new Promise(async ...)`, which loses errors |
| `missing-return` | `a.map(...)` or `a.filter(...)` with a callback that never returns anything |

## Rust

| Rule | What it reports |
|---|---|
| `question-mark` | A `match` that does what `?` does |
| `lock-across-await` | A lock from `std` that is still held at an `.await` |
| `missing-truncate` | A file opened to be written that keeps the end of its old content |
| `owned-parameter` | `&String`, `&Vec<T>` or `&PathBuf` as a parameter |
| `static-lifetime` ✓ | `'static` in the type of a constant, where it is implied |
| `needless-return` ✓ | `return` at the end of a function |
| `repeated-field` ✓ | `a: a` in a struct |
| `bool-comparison` | `a == true` |
| `nth-zero` | `.nth(0)` instead of `.next()` |

## Swift

| Rule | What it reports |
|---|---|
| `retain-cycle` | `var delegate: SomeDelegate?` in a class without `weak` |

Folders and files with names such as `Tests`, `Mocks`, `Examples` or `Benchmarks` count as tests. The compiler already reports unused variables and code that never runs, so xfmt doesn't.

## Luau

| Rule | What it reports |
|---|---|
| `implicit-global` | `count = 1` or `function save()` for a name that has no `local`, which makes a global |
| `deprecated-call` | `wait`, `spawn` and `delay` instead of `task.wait`, `task.spawn` and `task.delay` |

Both cover `.luau` files only, and so does `undefined-name`, which reports a name that is neither declared nor part of Luau or Roblox. In a test, the names of TestEZ and Jest count as well. If your program gets other names from outside, list them where Luau's own tools look for them, in `.luaurc`:

```json
{ "globals": ["store"] }
```

`undefined-name` and `implicit-global` skip a file that calls `getfenv` or `setfenv`. `unused-variable` leaves out parameters, the names of a `for` loop, a name before one that is used, and `local task = nil`, which keeps a file from using `task`. In `.lua` files, the other rules apply as in Luau.

The documentation that `---` and `--[=[` start is no `comment`.

## Go

| Rule | What it reports |
|---|---|
| `panic` | `panic(err)` in a function that could return the error |
| `defer-in-loop` | `defer a.Close()` in a loop, which keeps every file open until the function returns |
| `deferred-lock` | `defer mu.Lock()` right after `mu.Lock()`, which hangs |
| `copied-lock` | A parameter or receiver that copies a `sync.Mutex`, or a struct in the same file that holds one |
| `late-wait-group` | `wg.Add(1)` inside the goroutine that `wg.Wait()` should wait for |
| `bare-duration` | `time.Sleep(10)`, which waits 10 nanoseconds |
| `unread-assignment` | A value that nothing reads, such as an `err` that the next line replaces. It leaves out variables that a closure captures, that have their address taken, or whose methods are called. |
| `ineffective-break` | `break` at the end of a `case` in a loop, which only leaves the `select` or `switch`. It leaves out a `case` in a `switch` with nothing but `break`. |

In Go, `swallowed-error` reports:

- `if err != nil {}` with nothing in it
- `json.Unmarshal`, `os.WriteFile`, `os.Rename` and the like on a line of their own, also after `go` or `defer`. Write `_ =` before one whose error really doesn't matter.
- The same for a function or method that the repository declares, if it can return an error. A run on [some files](command-line.md#part-of-a-repository) reads the packages that those files call.
- `_` in place of the error when the other value is `nil` after a failure, as in `file, _ := os.Open(path)`

It doesn't report every error that is ignored. It leaves out `Close`, functions that print, tests, and an exported method of a value whose type isn't written in the same function, as in `s.store.Save()`.

## C and C++

| Rule | What it reports |
|---|---|
| `fallthrough` | A `case` that runs on into the next one and doesn't say so |
| `macro-parentheses` | A macro that the operators around it can split |
| `unbounded-write` | `gets`, `strcpy`, `sprintf`, or `scanf` with a plain `%s` |
| `lost-realloc` | `a = realloc(a, n)`, which loses the memory when it fails |
| `memset-length` | `memset` with a length of 0, from swapped arguments |
| `duplicate-include` | A header that is included twice |
| `include-guard` | A header without `#pragma once` or a guard |
| `header-namespace` | `using namespace` in a header |
| `catch-by-value` | `catch (Error e)` instead of `catch (const Error& e)` |

## Shell

| Rule | What it reports |
|---|---|
| `unquoted-variable` | `$@`, `$1`, `$dir/file`, `cp $(...)` or an operand of `[ ... ]` without double quotes |
| `unsafe-delete` | `rm -rf "$dir/"`, which deletes from the root of the disk if `dir` is empty |
| `unchecked-cd` | A `cd` that can fail in a script without `set -e`, so the next commands run in the wrong folder |
| `masked-failure` | `local a=$(...)` or `export a=$(...)`, which hides a failure from `set -e` |
| `lost-status` | `$?` in a test after an `echo` or `printf`, which already replaced the status |
| `early-expansion` | `trap "exit $?"`, or another value that the shell reads before the trap runs |
| `raw-read` | `while read a` without `-r`, which drops backslashes |
| `bash-in-sh` | Something that only Bash has in a script that starts with `#!/bin/sh` |

`undefined-name` reports a variable that a script never sets if its name is one letter away from one that it does set. A script that reads other files with `.` or `eval` is left alone.

`unquoted-variable` skips variables that the script only sets to plain words or numbers, and names that sound like a list, such as `flags`.

### Scripts in GitHub Actions and GitLab CI

The shell rules also check the scripts of a pipeline:

- In GitHub Actions, `run`, unless `shell` names something other than `bash` or `sh`.
- In GitLab CI, `script`, `before_script` and `after_script`. The items of a list run in one shell, so xfmt reads them as one script. In the steps of [`run`](https://docs.gitlab.com/ci/functions/), only `script` is shell, so `func`, `step` and their `inputs` are left alone.

xfmt knows a GitLab CI file by its name, such as `build.gitlab-ci.yml`, by the folder `.gitlab`, or by keys such as `stage` and `before_script` next to a `script`. It leaves out scripts that look like PowerShell, and commands that `!reference` or an alias brings in. `${{ ... }}` and `$[[ ... ]]` count as plain text.

Rules about a whole program, such as `unused-variable`, `unchecked-cd` and `undefined-name`, need a `#!` line, so they don't apply there.

## YAML

| Rule | What it reports |
|---|---|
| `undefined-alias` | An alias with no anchor above it |
| `ambiguous-boolean` | `yes`, `no`, `on` or `off` as a value, which some parsers read as text |

## CSS

| Rule | What it reports |
|---|---|
| `overridden-property` | A property that a shorthand further down in the same rule sets again, such as `padding-left` above `padding` |
| `unknown-property` | A property that CSS doesn't have, such as `text-size`. Names with a leading `-` are never reported. |
| `invalid-value` | A color such as `#abcde`, or a unit that CSS doesn't have, such as `10xp` |

## Tailwind and design systems

These rules look at the classes in Svelte, Vue, JSX and TSX, and in calls such as `cn(...)`, `clsx(...)`, `cva(...)` and `tv(...)`. They need no settings, no `node_modules` and no Node. Editors don't show them yet, like the rules across files.

| Rule | What it reports |
|---|---|
| `restyled-component` | A class that changes the color, type, inner spacing, shape, effects or motion of a component from the design system, such as `<Button class="bg-red-500">`. Classes for layout, such as `mt-2` or `w-full`, are fine. A component of your own that hands its classes on to one of the design system counts too. |
| `unknown-class` | A class that Tailwind makes no CSS for, such as `itmes-center`, `hvoer:p-2` or a color that the theme doesn't have |
| `dynamic-class` | A class that code puts together, such as `` `bg-${color}` ``, which Tailwind never sees. A choice between whole names is fine. |

- **Tailwind** is found by a CSS file with `@import "tailwindcss"`. It counts for the components of the same package, which is the nearest folder with a `package.json`. Tailwind 3 isn't supported, so projects that use it get no findings.
- **The design system** is the `ui` folder in shadcn's `components.json`. The components in it can use each other as they like.
- **Known classes** are those of Tailwind 4 and `tw-animate-css`, what `@theme`, `@utility` and `@custom-variant` add, and every class that a style sheet or a selector in the repository names.
- **If a plugin, a `@config` or a style sheet from a package can add more classes**, `unknown-class` only reports a name that is one letter away from a known one.

[Two settings](configuration.md#describe-the-design-system) add what xfmt can't find by itself.
