# What xfmt fixes, and how that differs from Ruff and Biome

xfmt fixes a finding only when the fix can't change what the code does. It reports the rest. There
is no option for it: `xfmt ./path` fixes, `xfmt --check ./path` only reports, and an `[[allow]]`
entry for a rule in `xfmt.toml` turns off its fix too. Protected and generated files, and files that
xfmt can't format, get no fixes. A second run never changes anything.

| Rule | Languages | Fix |
|---|---|---|
| `unused-import` | Python, TypeScript, JavaScript, Svelte, Vue | Deletes the name, or the import when nothing is left |
| `unsorted-imports` | Python, TypeScript, JavaScript, Svelte, Vue | Sorts the imports and joins those from one module |
| `unsorted-imports` | Swift | Sorts the imports in [the groups of swift-format](swift-differences.md#imports) |
| `prefer-const` | TypeScript, JavaScript, Svelte, Vue | `let` becomes `const` |
| `unused-variable` | TypeScript, JavaScript, Svelte, Vue | `catch (e)` becomes `catch` when nothing reads `e` |
| `empty-f-string` | Python | Drops the `f` |
| `negated-operator` | Python | `not a in b` becomes `a not in b` |
| `old-union` | Python | `Optional[A]` becomes `A \| None`, and `Union[A, B]` becomes `A \| B`. An import of `typing` that nothing uses any more goes too |
| `needless-return` | Rust | Drops a last `return` of a plain value |
| `repeated-field` | Rust | `a: a` becomes `a` |
| `static-lifetime` | Rust | `const A: &'static str` becomes `const A: &str` |

Like Ruff and Biome, xfmt assumes that modules can load in any order, unless an import is there only
to run code, as in `import "./setup"`. Nothing is ever sorted past such an import.

## Agreement

The numbers compare each run of imports, with its comments, after both tools fixed the same files.

| Languages | Compared with | Blocks | The same |
|---|---|---|---|
| Python | Ruff 0.17.8, `F401` and `I` | 29,532 | 29,254 (99.1%) |
| TypeScript and JavaScript | Biome 2.6.11, sorting | 12,106 | 12,100 (99.95%) |
| TypeScript and JavaScript | Biome 2.6.11, sorting and deleting | 12,106 | 12,087 (99.8%) |
| Svelte and Vue | Biome 2.6.11, sorting | 7,392 | 7,377 (99.8%) |
| Svelte and Vue | Biome 2.6.11, sorting and deleting | 7,123 | 6,800 (95.5%) |

`empty-f-string` and `negated-operator` changed 87 files, and 77 of them match Ruff's `F541`, `E713`
and `E714`. In the others, xfmt keeps the parentheses in `if (a is not b):`, or doesn't report the
expression because more than a name follows `not`.

## Python

- **`import *` stays where it is.** It can replace any name, so nothing is sorted past it. Ruff moves
  it. This is 120 of the 271 files that differ.
- **A comment directly above an import moves with it.** Ruff leaves the comment above the first
  import of a block in place. xfmt does that only at the top of a file.
- **Imports with a comment of their own are not joined with others.**
- **A name from two modules is not sorted.** With `from a import x` and `from b import x`, the last
  one wins, so xfmt reports the block and leaves it.
- **An unused import stays, but is reported,** when it may have a purpose:
  - A comment is on or directly above it, or a linter is told to ignore it.
  - It is inside `try` or `with`, or in `conftest.py`.
  - The file uses `eval`, `exec`, `globals` or `locals`, or builds `__all__` from parts.
  - A doctest, a type comment or a parameter has the same name. Pytest fixtures work that way.
- **Only annotations get `A | B`.** Elsewhere, such as in `cast(Optional[A], b)` or `Name = Optional[A]`,
  the type is a value that the program may look at. A type with a comment in it is reported and stays.
- **Blank lines after the imports stay as they are.** Ruff's `I` rule adds them.

In a block with nothing else in it, `pass` takes the place of the imports.

## TypeScript and JavaScript

- **An unused import of values is deleted only if the compiler would drop it too.** That is so in
  `.ts` and `.tsx` files under a `tsconfig.json` without `verbatimModuleSyntax` or a similar option.
  Elsewhere, loading the module may do something, so xfmt reports the import and leaves it. Biome
  marks this fix as unsafe and doesn't apply it by default. An unused name is always deleted when
  others from the same import stay, and so is an unused `import type`.
- **Code under `prettier-ignore` or `biome-ignore` is not sorted.** Biome sorts it.
- **A comment about the next line, such as `@ts-expect-error`, moves with its import,** also at the
  top of the file.
- **Names stay unsorted if a comment between them belongs to none of them.**
- **Exports and import attributes are not sorted.** Biome sorts both.
- **`catch (e)` keeps its `e` if a comment sits next to it,** or if the file uses `eval`.
- **`let` stays at the top of a script that is not a module,** since other scripts can change the
  variable.

## Svelte and Vue

- **An unused import of a whole module is never deleted,** because the markup may use it in a way that
  xfmt doesn't see.
- **A name counts as used if any script or the markup has it.** Biome deletes imports in a Vue
  `<script>` that only its `<script setup>` uses. This is most of the difference in the table.

## Rust

- **`return` stays if the value calls a method, or is a block or a macro.** Before Rust 2024, dropping
  it can keep a lock or a borrow alive for longer.
- **Nothing inside a macro is changed.**

## Reported only

- `loose-equality`, `singleton-comparison`, `literal-identity`, `bool-comparison`: the replacement can
  give another result.
- `needless-bool`: the condition may not be a boolean, or may hold a lock.
- `unused-variable`, except in `catch (e)`, and `self-assignment`, `useless-expression`, `same-operands`,
  `duplicate-case`: they often point at a mistake.
- `useless-catch`, `missing-raise`, `missing-interpolation`: the fix changes what the code does or shows.
- `comment`, `suppression`: xfmt never deletes a comment.

## How the fixes are checked

Each script compares a corpus formatted with fixes against one formatted without them.

- `scripts/fixes_python.py` compares the syntax trees, checks that every deleted name was unused, and
  runs Ruff's `F821` before and after to find names that became undefined.
- `scripts/fixes_typescript.py` compiles both versions with esbuild and compares the result.
- `scripts/fixes_rust.py` parses both versions with syn and compares them.
- `scripts/oracle_imports.py`, `scripts/oracle_organize.py` and `scripts/oracle_rewrites.py` make the
  comparisons with Ruff and Biome.
