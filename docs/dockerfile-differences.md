# How xfmt formats Dockerfiles

No official style exists, so xfmt has a plain one that changes little. A changed `RUN` line makes
the next build run it again, and a changed command could do something else. The usual choice between
two layouts is therefore the one that the author wrote.

```dockerfile
from  golang:1.27  as build
run apt-get update  && \
  apt-get install -y git\

  && rm -rf /var/lib/apt/lists/*
cmd [ "app","--port" , "80" ]
```

becomes

```dockerfile
FROM golang:1.27 AS build
RUN apt-get update  && \
    apt-get install -y git \
    && rm -rf /var/lib/apt/lists/*
CMD ["app", "--port", "80"]
```

## The style

- Instructions are in uppercase, along with the `AS` of a stage, the `CMD` and `NONE` of
  `HEALTHCHECK`, and the instruction after `ONBUILD`.
- One space follows an instruction and its options. The words of `FROM`, `COPY`, `ADD`, `EXPOSE`
  and `VOLUME` have one space between them.
- A list such as `CMD ["a", "b"]` has a space after each comma.
- Continued lines are indented by four spaces, or by `indent-width`. Lines that were deeper than the
  others go one more level in, for each depth that the instruction has.
- One space comes before the `\` at the end of a line. Blank lines inside an instruction go.
- A comment inside an instruction has the indentation of the line below it.
- At most two blank lines stay between instructions.

`indent-width` is four here by default, because most of the Dockerfiles that we counted use it.

## What stays as written

- the commands of `RUN`, `CMD` and `ENTRYPOINT`, apart from the start of each line. xfmt moves a
  `&&` nowhere, and keeps two spaces between two words.
- everything inside quotes and heredocs, and a line that continues a word, as in `ab\` with `cd`
  below it
- `ENV name value` and `MAINTAINER`, which are old but still work
- lines for a shell that xfmt can't read, such as PowerShell after `SHELL`
- the order of everything

`# syntax=`, `# escape=` and `# check=` at the top keep their place. After ``# escape=` ``, a
backquote continues a line. If a comment would turn into such a setting by moving to the top, it
doesn't move.

## Compared with dockerfmt

dockerfmt changes more. It formats the shell code of a `RUN`, puts each `&&` at the start of a line,
and turns `ENV a b` into `ENV a=b` and `MAINTAINER` into a `LABEL`. xfmt leaves those alone, so that
images build from the cache where they can. Both indent by four spaces.

## What xfmt never rewrites

- templates, such as `Dockerfile.j2` or a file with `{{ ... }}` around its instructions
- a file with a line that starts with no instruction, or with a heredoc that never ends. xfmt says
  where and why.
