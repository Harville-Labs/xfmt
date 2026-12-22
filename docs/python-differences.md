# Where xfmt's Python formatting differs from Ruff's

xfmt writes what `ruff format --line-length 100` writes, apart from the cases below. The numbers
come from `scripts/oracle.py` on 14,710 files, compared with Ruff 0.17.8.

## Nested brackets share a line

When a bracket holds one item and that item is itself in brackets, xfmt opens both on one line.
Ruff gives each its own line and level. This affects 2,500 files (17%).

Ruff:

```python
extension = DifferentialExtension(
    extension={
        "D": [Poly(1, x), Poly(1 / x, t1), Poly(1 / (x + 1), t2)],
        "Tfuncs": [log, Lambda(i, log(i + 1))],
    }
)
```

xfmt:

```python
extension = DifferentialExtension(extension={
    "D": [Poly(1, x), Poly(1 / x, t1), Poly(1 / (x + 1), t2)],
    "Tfuncs": [log, Lambda(i, log(i + 1))],
})
```

Reason: the outer level carries no information, and indentation is what makes nested code hard to
read. If the inner item fits on one line of its own, both formatters put it there. If the outer
bracket ends in a comma, both keep one item per line.

## Files always end up with Unix line endings

Ruff keeps `\r\n` in a file that uses it. xfmt writes `\n`, so a repository has one line ending.
This affects 12 files.

## `**` never has a space on one side

In a long expression that breaks over several lines, Ruff can write `x** 2`. xfmt writes `x**2`,
as both do elsewhere. This affects 6 files.

## A type or a long comment does not add parentheses

Ruff wraps a value in parentheses when the comment after it is too long. xfmt leaves it on its
line, because the parentheses do not shorten the comment.

```python
) -> Any:  # no specific return because the way we want our API to look does not play well with mypy
```

Ruff writes this as `-> (`, `Any` and `):  # no specific return ...` on three lines. This affects
3 files.

## Code inside an f-string stays on one line

Ruff can split a long replacement field of a triple-quoted f-string over several lines. xfmt keeps
the field on one line, because lines inside a string read as part of the text. This affects 2 files.

## Switched-off code keeps its trailing whitespace

Between `# fmt: off` and `# fmt: on`, xfmt keeps every byte. Ruff strips whitespace from the ends
of blank lines there, and starts formatting again after a statement with its own `# fmt: skip` or
`# fmt: off`. No file in the corpus is affected.

## Rare layouts that are not matched yet

These are gaps, not choices. Each affects one to three files, and the result means the same and is
stable. Together they cover the rest of the 30 files that differ.

- A string with single quotes and a nested quote in a raw f-string, or a triple-quoted f-string
  that ends in an escape, can keep the other kind of quote.
- A string that a backslash carries over a line gets no parentheses.
- A comment after an operator at the end of a line, inside a slice, or between the parts of a
  condition or comprehension can settle on a neighbouring line.
- The defaults of a very long `lambda`, a very long `:=` and a very long first item in `with` break
  at a different bracket.
- A chain of targets such as `a = b[c[d]] = e.f()` can break inside a target.
- The blank line before a comment that follows a nested definition or `if` block can differ.

## What xfmt refuses to format

xfmt leaves a file as it is, and says where and why, when it cannot be sure of the result:

- a syntax error
- a comment inside an f-string's braces
- a carriage return without a line feed
- `# fmt: off` inside a block whose indentation has to change
- a statement that does not read back with the same tokens, structure and comments
