# How xfmt formats Svelte and Vue files

xfmt formats the scripts, the markup and the styles of `.svelte` and `.vue` files. The layout is the
one that Prettier 3.10.3 writes at a line width of 100, with prettier-plugin-svelte 4.2.0 for Svelte,
apart from the cases below and those on the pages for [TypeScript](typescript-differences.md) and
[CSS](css-differences.md). Scripts and styles are never indented, which is
`svelteIndentScriptAndStyle: false` in Prettier.

| | Files | Identical to Prettier | Lines that match |
| --- | --- | --- | --- |
| Svelte | 368 | 95.4% | 99.7% |
| Vue | 450 | 84.9% | 95.7% |

Most of the Vue files that differ hold SCSS, Less or Stylus, which xfmt doesn't format. Of the 385
without such code, 98.4% are identical. The numbers come from `scripts/oracle_component.py`, which
compares lists, parentheses and other choices of the TypeScript page in Prettier's style.

## Space that shows on the page stays

A browser shows the space between two words, two links or a word and an `{expression}`. xfmt never
adds space there or removes it. The brackets of a tag move to another line instead:

```vue
<p>
  Read the
  <a class="font-medium underline underline-offset-4" href="/docs/getting-started">{{
    title
  }}</a>.
</p>
```

`scripts/oracle_component.py` compiles each file with the Svelte or Vue compiler before and after
formatting, and compares the code that comes out.

- `<pre>`, `<textarea>` and elements with `v-pre` are copied as they are.
- Text in an element whose classes or styles keep space, such as `whitespace-pre-wrap`, keeps every
  space and line break.
- In Vue, a space on one line between two inline elements stays a space, and a line break stays a
  line break. Vue removes the second and keeps the first, so Prettier can change the page there.
- An element counts as inline if a class, a `style` attribute or the file's own CSS makes it inline.

## Other differences in Svelte

- Text and expressions stay within the line width. The plugin lets some of them go past it.
- Scripts, markup and styles keep their order.
- Svelte 4 shows the space at the end of an element, and Svelte 5 removes it. xfmt puts the
  line break inside the closing tag there, unless the file uses runes, snippets or other syntax that
  only Svelte 5 has. The plugin assumes Svelte 5.
- An empty block such as `{#if a}{/if}` gets no blank line.

## What stays as it is written

- Styles in SCSS, Less, Sass or Stylus, templates in Pug, and Vue's custom blocks.
- Scripts in another language, such as `lang="coffee"`, and scripts or styles with a `src`.
- Code in the markup that xfmt can't read, and Vue values with entities such as `&quot;`.
- `srcset`, and `allow` on an `<iframe>`, in Vue.
- The element after `<!-- prettier-ignore -->` or `<!-- biome-ignore format: reason -->`. In Svelte,
  also what is between `<!-- prettier-ignore-start -->` and `<!-- prettier-ignore-end -->`.
  `prettier-ignore-attribute` isn't supported.

## Files that xfmt leaves alone

xfmt reports a file and doesn't change it when:

- an element, a tag, a comment or a block is never closed, or closes nothing. HTML lets you leave out
  `</li>` and `</p>`, but xfmt needs them.
- a script does not parse. As in HTML, `</script>` ends a script even inside a string.
- the markup is nested too deeply.
- the result doesn't have the same content as the file, which would be a bug in xfmt.

## Names that the markup can use

`unused-import` and `prefer-const` only report a name that appears nowhere else in the file. In Vue
files, `MyButton` and `my-button` count as the same name. Both rules are silent if the file loads
its template or styles from another file.
