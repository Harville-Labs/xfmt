# Where xfmt's shell formatting differs from shfmt's

xfmt writes what `shfmt -i 2` writes, apart from the cases below. The numbers come from
`scripts/oracle_shell.py` on 1,667 scripts from package caches, system folders and projects,
compared with shfmt 3.15.0. shfmt can read 1,514 of them. With the first four differences turned
off, xfmt writes the same text for 1,425, and 36 more differ only where xfmt keeps backquotes.

Blocks are indented by two spaces unless `indent-width` says otherwise. Most of those scripts and
Google's guide use two. The branches of a `case` stay at its own level, as in shfmt. xfmt never adds
or removes a quote.

## Short groups stay on one line

shfmt puts every command of a group on its own line once there are two, or keeps the author's odd
mix. xfmt keeps `{ ... }`, `( ... )`, `$( ... )` and the branch of a `case` on one line if the author
wrote it that way and it fits in the line width.

shfmt:

```sh
[ -f "$file" ] || {
  echo "no $file" >&2; exit 1
}
case $1 in
--name)
  name=$2; shift 2
  ;;
esac
```

xfmt:

```sh
[ -f "$file" ] || { echo "no $file" >&2; exit 1; }
case $1 in
--name) name=$2; shift 2 ;;
esac
```

Reason: a check with its exit, or a list of options, reads best with one case on each line.

## An `if` opens as a whole

If one part of an `if` or a loop takes several lines, all its parts do. shfmt can leave
`else b; fi` on one line below them. The body of a function with more than one command goes on its
own lines too.

## Commands inside double quotes stay as written

shfmt also formats the commands in `"$(a  >b)"`. xfmt leaves everything between double quotes alone,
and everything in a here-document.

## Extra blank lines go

xfmt removes blank lines at the start and the end of a file or a block. Like shfmt, it keeps at most
one between commands.

## Backquotes stay if they hold an escape or a comment

Both turn `` `a` `` into `$(a)`. In backquotes, a backslash before `\`, `$`, `` ` `` or `"` means
something else than in `$(...)`, so xfmt leaves those as they are, along with comments,
here-documents and `case` in backquotes. shfmt rewrites the backslashes.

## Smaller cases

- A redirection stays where it is. shfmt moves one in the middle of a command to the end.
- Arithmetic gets even spaces only where xfmt knows every operator, and never in the index of an
  array.
- `[[ -a file ]]` keeps its `-a`, which shfmt turns into `-e`.
- A comment below the `;;` of a branch goes at the level of the patterns.

## What xfmt never rewrites

- scripts whose `#!` line names something else than `sh`, `bash`, `dash` or `ash`, and `.zsh` files
- templates, such as `.sh.tpl` files or a script with `{{ ... }}` in it
- a file with carriage returns, because a shell reads them as part of a word. xfmt says so.
- anything it can't read, such as a syntax error or `${ ...; }`. xfmt says where and why.
