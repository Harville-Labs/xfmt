# Where xfmt's YAML formatting differs from Prettier's

xfmt writes what Prettier 3.8.1 writes with `printWidth: 100`, apart from the cases below. The
numbers come from `scripts/oracle_config.py` on 1,031 files, many of them Kubernetes manifests, and
on 5,307 varied files from package caches and projects. xfmt never sorts keys, never adds or
removes quotes, and never changes the text of a `|` or `>` block.

## Two spaces before a comment

```yaml
replicas: 3  # one for each node
```

Reason: yamllint asks for two by default, so Prettier's single space fails its `comments` rule.

Flux's markers, such as `# {"$imagepolicy": ...}`, keep one space, because Flux writes them that way
each time it updates an image.

## No spaces inside braces

```yaml
limits: {cpu: "1", memory: 2Gi}
```

Reason: yamllint allows none by default, so Prettier's `{ cpu: "1" }` fails its `braces` rule. A space
stays between two opening braces, because `{{` opens a template.

## Comments lined up on purpose stay lined up

Comments that share a column on neighbouring lines stay in one column, as close as the longest line
allows. A comment on a line of its own that continues one of them stays below it. Prettier removes
the extra spaces and can move the value.

Prettier:

```yaml
target:
  95% # the coverage of each commit
  # "auto" compares it with its parent
if_not_found: success # when there is no parent
```

xfmt:

```yaml
target: 95%            # the coverage of each commit
                       # "auto" compares it with its parent
if_not_found: success  # when there is no parent
```

## Collections inside brackets are indented once

A long collection in brackets goes on the line after its key, as in Prettier. YAML wants every line
of it, the closing bracket included, to be deeper than the key, and js-yaml refuses the file
otherwise. xfmt also fixes files that break this rule. Inside the outer brackets the rule no longer
matters, so there xfmt keeps a bracket on the line of its key, and shares the line between `[` and
`{` when a list holds a single mapping. Prettier indents twice for each level.

Prettier:

```yaml
strategy:
  {
    matrix:
      {
        os: [ubuntu-latest, macos-latest, windows-latest],
        python-version: ["3.12", "3.13", "3.14"],
      },
  }
```

xfmt:

```yaml
strategy:
  {
    matrix: {
      os: [ubuntu-latest, macos-latest, windows-latest],
      python-version: ["3.12", "3.13", "3.14"],
    },
  }
```

Rows of numbers in a long list fill the page width instead of taking a line each.

## Quotes around text that a tool fills in are kept

Prettier turns `'{{ .Tag }}'` into `"{{ .Tag }}"`. xfmt keeps the quotes when the text has `{{`,
`{%` or `${NAME}`. The text that replaces them can hold a `"` or a `\`, which mean something else in
double quotes. GitHub's `${{ }}` is replaced after the file is read, so it gets double quotes.

## A block's text is never changed

Prettier removes spaces at the end of the lines of a `|` block, which changes the value. xfmt keeps
them. When a file ends inside a block without a line break, xfmt adds none, because the break would
become part of the value.

## Comments keep the line they are on

Prettier moves a comment from the line after `-`, an anchor or a tag up to that line. xfmt leaves it
where it is.

## Anchors do not move a value to the next line

When a plain value of several lines has an anchor, Prettier can put both on the next line. xfmt
keeps them next to the key.

## What xfmt never rewrites

- files encrypted with SOPS: a top-level `sops` key, or a value with `ENC[AES256_GCM` in it.
  These are not linted either.
- lockfiles: names that end in `-lock` or `.lock` before the extension, such as `pnpm-lock.yaml`
- templates: Go or Jinja code outside quotes and blocks, as in Helm charts and Ansible roles. xfmt
  lints them and says nothing about their format.
- a file with a `# prettier-ignore` comment. The whole file is left alone, not only the next value.
- anything that YAML parsers read in different ways, such as a tab in the indentation, `a: b: c`, a
  value on the line of `---`, or a tag written as `!<...>`. The same goes for keys written with `?`.
  xfmt says where and why.
