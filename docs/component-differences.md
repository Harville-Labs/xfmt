# How xfmt formats Svelte and Vue files

xfmt formats and lints the top-level `<script>` elements of `.svelte` and `.vue` files with its
TypeScript and JavaScript rules. It never changes a byte outside them. The layout is the one that
Prettier 3.10.3 with prettier-plugin-svelte 4.2.0 writes at a line width of 100, apart from what
[the TypeScript page](typescript-differences.md) lists and the cases below. Scripts in Svelte files
are indented by one level, and scripts in Vue files are not. `scripts/oracle_component.py` makes the
comparison.

## A typed pattern stays on one line

When `let { ... }: Type = ...` is too long, xfmt opens the type. Prettier and Biome open the pattern
first. This affects 321 of 4,845 Svelte scripts (7%). `.ts` files have the same difference, but
none of the 15,498 files that the TypeScript page counts contains such a pattern.

Prettier:

```ts
let {
  id,
  value = $bindable(""),
}: { id: string; value?: string; available: string[] | undefined } = $props();
```

xfmt:

```ts
let { id, value = $bindable("") }: {
  id: string;
  value?: string;
  available: string[] | undefined;
} = $props();
```

Reason: this is how xfmt already formats TypeScript, and the same code gets the same layout in every
file.

## Windows line endings are kept

xfmt doesn't change the markup, so a script with `\r\n` keeps it. The file would otherwise mix two
kinds of line endings.

## Scripts that xfmt leaves alone

- Scripts with a `src`, and empty ones.
- Scripts in another language, by `lang` or `type`, such as `lang="coffee"` or
  `type="text/ecmascript-6"`.
- Scripts inside an element, a `{#if}` block or a `<template>`.

xfmt reports a file and doesn't change it when a tag, comment or block in its markup is never closed
or closes nothing, when it has more than two scripts, or when a script does not parse. As in HTML,
`</script>` ends a script even inside a string.

## Names that the markup can use

`unused-import` and `prefer-const` only report a name that appears nowhere else in the file. In Vue
files, `MyButton` and `my-button` count as the same name. Both rules are silent if the file loads
its template or styles from another file.
