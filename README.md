# xfmt

One command that formats and lints every language in a repository, built for code written by agents.

```sh
xfmt ./path
```

xfmt formats files in place and prints only the lint findings that are left. No output means the code is clean.

| Exit code | Meaning |
|---|---|
| 0 | Clean |
| 1 | Findings to fix |
| 2 | xfmt could not run, for example because of a mistake in `xfmt.toml` |

`xfmt --check` changes nothing and reports unformatted files as findings. Use it in CI.

## Speed

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/benchmark-dark.svg">
  <img alt="Bar chart of how many times faster xfmt is than Ruff, Black, oxfmt, Biome, Prettier and rustfmt. The numbers are in the table below." src="docs/benchmark-light.svg">
</picture>

On code that is already formatted, which is most runs, xfmt is faster than every tool here. The first time it formats a project, saving the files takes most of the time, so the fastest tools finish close together, and Ruff is slightly ahead of xfmt.

<details>
<summary>Times and method</summary>

<!-- benchmark table -->
| Language | Tool | Already formatted | xfmt is faster by | First time | xfmt is faster by |
|---|---|---|---|---|---|
| Python | **xfmt** | 34 ms (33 ms to 51 ms) |  | 133 ms (119 ms to 158 ms) |  |
| Python | Ruff 0.17.8 | 58 ms (54 ms to 92 ms) | 1.7× | 110 ms (103 ms to 157 ms) | 0.8× |
| Python | Black 26.12.0 | 4.8 s (4.6 s to 5.8 s) | 141× | 15.4 s (14.0 s to 16.2 s) | 116× |
| TypeScript and JavaScript | **xfmt** | 31 ms (24 ms to 54 ms) |  | 151 ms (127 ms to 186 ms) |  |
| TypeScript and JavaScript | oxfmt 0.84.0 | 73 ms (59 ms to 105 ms) | 2.3× | 173 ms (140 ms to 224 ms) | 1.1× |
| TypeScript and JavaScript | Biome 2.6.11 | 135 ms (113 ms to 168 ms) | 4.3× | 204 ms (159 ms to 308 ms) | 1.4× |
| TypeScript and JavaScript | Prettier 3.10.3 | 6.1 s (5.7 s to 7.4 s) | 194× | 6.2 s (5.7 s to 7.2 s) | 41× |
| Rust | **xfmt** | 45 ms (32 ms to 62 ms) |  | 114 ms (80 ms to 155 ms) |  |
| Rust | rustfmt 1.11.0-stable | 436 ms (400 ms to 716 ms) | 9.8× | 490 ms (437 ms to 585 ms) | 4.3× |
<!-- end of benchmark table -->

Times are medians, with the fastest and slowest run in brackets. Each language uses 1,500 real files, in folders of 15. Every tool runs with its default threads, a line width of 100 and no cache, and the tools take turns. rustfmt has no threads, so it gets one process per core. Black and Prettier ran 3 times and the rest 15 times. Other programs were running on the machine.

`scripts/benchmark.py` runs the benchmark and `scripts/benchmark_chart.py` redraws the chart and this table.

</details>

## Install

```sh
cargo install --git ssh://git@github.com/Harville-Labs/xfmt xfmt
```

## pre-commit

Add this to `.pre-commit-config.yaml`, with `rev` set to a commit or tag:

```yaml
repos:
  - repo: https://github.com/Harville-Labs/xfmt
    rev: <commit or tag>
    hooks:
      - id: xfmt
```

The hook formats the staged files and fails the commit if it changed anything or found a problem. Stage the changes and commit again. `xfmt-check` is the same hook without the formatting.

## Exceptions

There is no comment that silences a rule. Exceptions go in `xfmt.toml` at the root of the repository, where a reviewer sees them, and each one needs a reason:

```toml
exclude = ["generated/"]

[[allow]]
rule = "comment"
paths = ["docs/examples/**"]
reason = "The examples teach through their comments."
```

Paths use `.gitignore` syntax. xfmt already skips ignored files, generated files, `migrations`, `node_modules`, `vendor` and `third_party`.
