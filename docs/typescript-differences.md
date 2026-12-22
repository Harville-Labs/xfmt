# Where xfmt's TypeScript and JavaScript formatting differs from Biome's

xfmt writes what `biome format` writes with a line width of 100 and an indent of two spaces, apart
from the cases below. The numbers come from `scripts/oracle_typescript.py` on 15,483 files, compared
with Biome 2.6.11. Of those, 110 differ for a reason other than the first two sections.

## Nested brackets share a line

When a bracket holds one item and that item is itself in brackets, xfmt opens both on one line.
Biome gives each its own line and level. This affects 1,684 files (11%).

Biome:

```ts
app.use(
  cors({
    origin: "https://example.com",
    methods: ["GET", "POST"],
  }),
);
return [
  {
    name: "first",
    size: 1,
  },
];
```

xfmt:

```ts
app.use(cors({
  origin: "https://example.com",
  methods: ["GET", "POST"],
}));
return [{
  name: "first",
  size: 1,
}];
```

Reason: the outer level carries no information, and indentation is what makes nested code hard to
read. If the inner call fits on one line of its own, both formatters put it there.

## A chain of conditions stays at one level

Biome indents each further `? :` of a chain. xfmt keeps them all at one level, like `else if`. This
affects 392 more files (3%).

Biome:

```ts
const size =
  countOfItems > 100
    ? "large basket"
    : countOfItems > 10
      ? "medium basket"
      : "small basket or none at all";
```

xfmt:

```ts
const size =
  countOfItems > 100
    ? "large basket"
    : countOfItems > 10
    ? "medium basket"
    : "small basket or none at all";
```

Reason: a long chain would otherwise drift to the right, though its branches are equals. The same
holds for conditional types.

## `// prettier-ignore` works

xfmt leaves the statement or member after `// prettier-ignore` alone, as it does after
`// biome-ignore format: <reason>`. Biome ignores the first form and formats the code. This explains
18 of the 110 files.

## Parentheses that matter are kept

Biome 2.6.11 writes `type A = B & (C extends D ? E : F)` without the parentheses when the
intersection starts with `&`, which gives the type another meaning. xfmt keeps them.

## Files always end up with Unix line endings

xfmt writes `\n`, so a repository has one line ending. JavaScript reads both kinds as `\n`, even
inside a template.

## Code that xfmt leaves alone

xfmt reports these files and does not change them:

- Code nested more than about 160 levels deep.
- A line break written as U+2028 or U+2029 between two tokens.
- `(let)[a] = 1`, where the parentheses keep `let` from starting a declaration.

## Rare layouts that are not matched yet

These are gaps, not choices. Each affects a few files, and the result means the same and is stable.

- A comment in an unusual place can settle on a neighbouring line. Examples are a comment before
  the `:` of a `case`, after the `=` of a chain of assignments, or between a type and the `{` of a
  function.
- The blank line between a comment and a statement that starts with `;` is kept where Biome drops
  it, and the one at the end of a file that holds only comments is dropped where Biome keeps it.
- An old-style assertion such as `<T>a.b(c)` breaks inside its call, not around it.
- Code inside a template that covers several lines can be indented from another level.
