# Speed

![Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, clang-format with clang-tidy, yamlfmt and Prettier with yamllint, Taplo, Tombi, gofmt with golangci-lint, Stylelint with oxfmt or Prettier, and shfmt with ShellCheck. The numbers are in the table below.](benchmark-light.svg#only-light)
![Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, clang-format with clang-tidy, yamlfmt and Prettier with yamllint, Taplo, Tombi, gofmt with golangci-lint, Stylelint with oxfmt or Prettier, and shfmt with ShellCheck. The numbers are in the table below.](benchmark-dark.svg#only-dark)

Every time covers linting and formatting. A formatter that doesn't lint is paired with the linter people usually run beside it. The gap is smaller the first time xfmt formats a project, because saving the files takes most of that time.

## Times

<!-- benchmark table -->
| Language | Tool | Already formatted | xfmt is faster by | First time | xfmt is faster by |
|---|---|---|---|---|---|
| Python | **xfmt** | 37 ms (37 ms to 40 ms) |  | 143 ms (139 ms to 145 ms) |  |
| Python | Ruff 0.17.8 | 127 ms (124 ms to 132 ms) | 3.4× | 253 ms (246 ms to 256 ms) | 1.8× |
| Python | Black 26.12.0 + Flake8 7.5.0 | 5.9 s (5.6 s to 5.9 s) | 158× | 12.2 s (11.5 s to 12.5 s) | 85× |
| TypeScript and JavaScript | **xfmt** | 26 ms (25 ms to 29 ms) |  | 122 ms (118 ms to 125 ms) |  |
| TypeScript and JavaScript | oxfmt 0.84.0 + oxlint 1.99.0 | 112 ms (108 ms to 115 ms) | 4.3× | 191 ms (187 ms to 194 ms) | 1.6× |
| TypeScript and JavaScript | Biome 2.6.11 | 205 ms (204 ms to 207 ms) | 7.8× | 260 ms (255 ms to 265 ms) | 2.1× |
| TypeScript and JavaScript | Prettier 3.10.3 + ESLint 10.17.0 | 7.8 s (7.7 s to 7.9 s) | 298× | 8.3 s (8.3 s to 8.5 s) | 68× |
| Rust | **xfmt** | 15 ms (12 ms to 17 ms) |  | 36 ms (35 ms to 42 ms) |  |
| Rust | rustfmt 1.11.0 + Clippy 0.1.100 | 949 ms (942 ms to 963 ms) | 64× | 1.0 s (1.0 s to 1.0 s) | 28× |
| TOML | **xfmt** | 22 ms (21 ms to 25 ms) |  | 95 ms (93 ms to 105 ms) |  |
| TOML | Taplo 0.9.3 | 829 ms (821 ms to 849 ms) | 37× | 978 ms (964 ms to 986 ms) | 10× |
| TOML | Tombi 1.12.1 | 313 ms (307 ms to 323 ms) | 14× | 359 ms (351 ms to 373 ms) | 3.8× |
| YAML | **xfmt** | 23 ms (22 ms to 24 ms) |  | 99 ms (95 ms to 101 ms) |  |
| YAML | yamlfmt 0.21.0 + yamllint 1.38.0 | 13.1 s (13.0 s to 13.3 s) | 564× | 13.2 s (13.2 s to 13.2 s) | 133× |
| YAML | Prettier 3.10.3 + yamllint 1.38.0 | 16.9 s (16.7 s to 17.0 s) | 726× | 17.1 s (16.9 s to 17.1 s) | 173× |
| C | **xfmt** | 36 ms (33 ms to 41 ms) |  | 69 ms (67 ms to 75 ms) |  |
| C | clang-format 23.1.1 + clang-tidy 23.1.1 | 3.0 s (3.0 s to 3.1 s) | 84× | 3.1 s (3.1 s to 3.3 s) | 46× |
<!-- end of benchmark table -->

## Method


Times are medians, with the fastest and slowest run in brackets. Each tool uses its default rules and threads and no cache, and the tools take turns. Formatters use a line width of 100. Pairs run one after the other. Pairs with Black, Prettier, Stylelint, yamlfmt, clang-format, gofmt or shfmt ran 3 times, and the rest 15 times. Other programs were running on the machine.

Every language uses 1,500 real files, except Rust, C and Go. Their linters only take code that compiles, so Rust uses xfmt's own source, with its dependencies already compiled, and C uses 320 source files and their headers from AWS-LC. Go uses the source of golangci-lint without its tests, with the indentation removed for the first run. ShellCheck runs on 15 files at a time, as it has no threads. clang-tidy has no default checks, so it runs its `bugprone` ones.

xfmt fixes some lint findings as it runs. Ruff, Biome, oxlint and ESLint do the same here.

The linters don't check the same things. Clippy and golangci-lint check types as well, which xfmt doesn't do. oxfmt and Prettier have no linter for JSON.

xfmt also compares the files of a repository with each other, which makes a full run slower. The 1,500 files are picked at random from many projects, so most of their imports lead nowhere, and that makes xfmt slower here than in a real project.

`scripts/benchmark.py` runs the benchmark and `scripts/benchmark_chart.py` redraws the chart and this table. Both are in [the repository](https://github.com/Harville-Labs/xfmt/tree/main/scripts).
