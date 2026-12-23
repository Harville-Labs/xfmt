# Where xfmt's JSON formatting differs from Prettier's

xfmt writes what `prettier` writes with `--print-width 100` and `--trailing-comma none`, apart from
the cases below. With those switched off, 99.9% of 4,298 JSON files from package caches and projects
are identical to Prettier 3.10.3, and 99.5% of 4,280 to Biome 2.6.11. The numbers come from
`scripts/oracle_web.py`.

It formats `.json`, `.jsonc`, `.json5`, `.webmanifest` and `.code-workspace`, and files such as
`.babelrc`, `.swcrc` and `.jshintrc`. `.prettierrc`, `.eslintrc` and `.stylelintrc` can also hold
YAML, so xfmt formats them only if they start with `{`.

## What a program wrote with two spaces doesn't change

An array stays on several lines when it was written that way. Prettier joins it if it fits.

```json
{
  "files": [
    "dist"
  ]
}
```

Reason: this is what `JSON.stringify(value, null, 2)` and `json.dump(value, file, indent=2)` write. A
file that a program rewrites would otherwise need formatting after every run. Of 2,926 such files, xfmt
changes none and Prettier 306. Setting `indent-width` to anything else than 2 gives this up.

An array of numbers keeps its rows for the same reason, as in TOML. A long row wraps at the line
width.

## Small objects in an array can share a line

```json
{ "options": [{ "id": 1, "name": "a" }, { "id": 2, "name": "b" }] }
```

Prettier always gives each object its own line here. xfmt and Biome do so only if they don't fit, or
if the array was broken already.

## Numbers and strings stay as they are written

Prettier turns `1e+18` into `1e18`. xfmt changes no number and no quote, and
never sorts or removes a key.

## Commas

xfmt never adds a comma after the last item, and removes one that is there. Every reader accepts the
result, while many reject such a comma. Prettier adds them to `.jsonc` files unless told otherwise.

A `/* */` comment stays on the side of the comma where it was written.

## `package.json` and `composer.json`

Every value gets its own line, as npm and Prettier write it. xfmt keeps blank lines between entries,
which Prettier removes.

## What xfmt never rewrites

- files over 1 MB, which are data. xfmt doesn't lint these either.
- a file that is one line of more than 100 columns, or more than `line-width` if that is wider. A
  program wrote it. It is still linted.
- lockfiles such as `package-lock.json`, files encrypted with SOPS, and the `Contents.json` files of
  Xcode. These are not linted either.
- `.jsonl` and `.ndjson`, where every line is a record
- anything it can't read, such as a comment between a key and its value. xfmt says where and why.
