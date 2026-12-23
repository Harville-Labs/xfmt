# Where xfmt's CSS formatting differs from Prettier's

xfmt writes what `prettier` writes with `--print-width 100`, apart from the cases below. With those
switched off, 98.6% of 1,724 CSS files from package caches and projects are identical to
Prettier 3.10.3. As shipped, 96.5% are. The numbers come from `scripts/oracle_web.py`.

It formats `.css`, with nesting, layers, container queries and the directives of Tailwind 4. It never
moves, merges or removes a declaration, a selector or a rule. SCSS and Less aren't supported.

## At-rules are tidied too

```css
@layer base, components;
@container card (width >= 28rem) {
}
@plugin "@tailwindcss/typography";
```

Prettier leaves `@layer base,components`, `(width>=28rem)` and the quotes after `@plugin` and
`@source` as they are written. xfmt gives them the same spaces and quotes as the rest of the file, as
Biome does. It also joins repeated spaces in `@apply`.

## Lines end at 100 columns

Prettier doesn't count the `;` or `,` that follows a long value, so some of its lines are 101 columns
long. xfmt counts it. Neither counts a comment after the `;`.

## Grid tracks aren't broken inside `minmax()`

```css
.page {
  grid-template-columns:
    [full-start] minmax(1rem, 1fr) [main-start] minmax(0, 40rem) [main-end] minmax(1rem, 1fr)
    [full-end];
}
```

Prettier breaks the arguments of `minmax()` when the tracks were written on one line. Tracks that
were written on several lines keep their lines in both.

## Slashes and products

`grid-area: 1/-1` becomes `1 / -1` in every grid property. In other properties, a `/` keeps the spaces
it has. A `*` or `/` in `calc()` has spaces around it at every depth.

## Font lists that start with a hyphen

`-apple-system, BlinkMacSystemFont, sans-serif` stays on one line if it fits. Prettier gives each name
its own line because of the leading hyphen.

## What stays as it is written

- the value of a custom property that is a `{}` block, and an empty one such as `--x: ;`
- escaped quotes in a string, such as `'it\'s'`
- an attribute value without quotes that isn't a valid name, such as `[data-a=1]`. Browsers skip that
  rule, and adding quotes would switch it on.
- `@charset`, which browsers only accept in one exact form
- the rule or declaration after `/* prettier-ignore */` or `/* biome-ignore format: reason */`

## What xfmt never rewrites

- minified files, which xfmt doesn't lint either. These have `.min.` in their name, or lines of more
  than 200 bytes and four statements on average.
- files over 1 MB
- anything it can't read. That includes a declaration without a colon, an unclosed bracket, string or
  comment, a `;` or a custom property outside a rule, `<!--`, and more than 64 levels of nesting.
  xfmt says where and why.
