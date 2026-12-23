# Speed

![Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, clang-format with clang-tidy, yamlfmt and Prettier with yamllint, Taplo, Tombi, gofmt with golangci-lint, Stylelint with oxfmt or Prettier, and shfmt with ShellCheck. The numbers are in the table below.](benchmark-light.svg#only-light)
![Bar chart of how many times faster xfmt is at linting and formatting than Ruff, Black with Flake8, oxfmt with oxlint, Biome, Prettier with ESLint, rustfmt with Clippy, clang-format with clang-tidy, yamlfmt and Prettier with yamllint, Taplo, Tombi, gofmt with golangci-lint, Stylelint with oxfmt or Prettier, and shfmt with ShellCheck. The numbers are in the table below.](benchmark-dark.svg#only-dark)

Every time covers linting and formatting. A formatter that doesn't lint is paired with the linter people usually run beside it. The gap is smaller the first time xfmt formats a project, because saving the files takes most of that time.

## Times

<!-- benchmark table -->
| Language | Tool | Already formatted | xfmt is faster by | First time | xfmt is faster by |
|---|---|---|---|---|---|
| Python | **xfmt** | 49 ms (45 ms to 86 ms) |  | 208 ms (165 ms to 703 ms) |  |
| Python | Ruff 0.17.8 | 148 ms (128 ms to 185 ms) | 3.0× | 278 ms (260 ms to 404 ms) | 1.3× |
| Python | Black 26.12.0 + Flake8 7.5.0 | 6.9 s (6.4 s to 7.4 s) | 140× | 13.4 s (13.1 s to 14.0 s) | 64× |
| TypeScript and JavaScript | **xfmt** | 33 ms (31 ms to 63 ms) |  | 136 ms (130 ms to 175 ms) |  |
| TypeScript and JavaScript | oxfmt 0.84.0 + oxlint 1.99.0 | 119 ms (113 ms to 174 ms) | 3.6× | 201 ms (194 ms to 274 ms) | 1.5× |
| TypeScript and JavaScript | Biome 2.6.11 | 231 ms (215 ms to 316 ms) | 6.9× | 287 ms (271 ms to 541 ms) | 2.1× |
| TypeScript and JavaScript | Prettier 3.10.3 + ESLint 10.17.0 | 8.0 s (8.0 s to 8.2 s) | 240× | 8.9 s (8.4 s to 9.5 s) | 65× |
| Rust | **xfmt** | 18 ms (16 ms to 20 ms) |  | 52 ms (46 ms to 2.3 s) |  |
| Rust | rustfmt 1.11.0 + Clippy 0.1.100 | 1.5 s (1.4 s to 9.4 s) | 82× | 1.6 s (1.5 s to 5.9 s) | 31× |
| TOML | **xfmt** | 23 ms (22 ms to 38 ms) |  | 106 ms (98 ms to 179 ms) |  |
| TOML | Taplo 0.9.3 | 842 ms (826 ms to 2.3 s) | 37× | 1.0 s (1.0 s to 1.3 s) | 9.7× |
| TOML | Tombi 1.12.1 | 320 ms (308 ms to 395 ms) | 14× | 402 ms (360 ms to 617 ms) | 3.8× |
| YAML | **xfmt** | 25 ms (24 ms to 29 ms) |  | 103 ms (100 ms to 124 ms) |  |
| YAML | yamlfmt 0.21.0 + yamllint 1.38.0 | 14.9 s (13.4 s to 15.2 s) | 590× | 13.9 s (13.8 s to 14.0 s) | 135× |
| YAML | Prettier 3.10.3 + yamllint 1.38.0 | 18.5 s (17.5 s to 20.4 s) | 730× | 18.5 s (17.8 s to 23.4 s) | 179× |
| C | **xfmt** | 40 ms (35 ms to 48 ms) |  | 102 ms (74 ms to 263 ms) |  |
| C | clang-format 23.1.1 + clang-tidy 23.1.1 | 4.0 s (3.7 s to 4.3 s) | 100× | 3.7 s (3.6 s to 4.7 s) | 37× |
| Go | **xfmt** | 19 ms (18 ms to 21 ms) |  | 53 ms (36 ms to 101 ms) |  |
| Go | gofmt 1.27.0 + golangci-lint 2.16.0 | 2.4 s (2.4 s to 2.5 s) | 125× | 2.5 s (2.4 s to 3.5 s) | 48× |
| JSON | **xfmt** | 27 ms (25 ms to 32 ms) |  | 72 ms (61 ms to 267 ms) |  |
| JSON | oxfmt 0.84.0 | 56 ms (54 ms to 58 ms) | 2.1× | 146 ms (128 ms to 221 ms) | 2.0× |
| JSON | Biome 2.6.11 | 132 ms (126 ms to 138 ms) | 4.9× | 190 ms (165 ms to 300 ms) | 2.7× |
| JSON | Prettier 3.10.3 | 2.5 s (2.4 s to 2.5 s) | 92× | 3.6 s (3.5 s to 3.9 s) | 51× |
| Shell | **xfmt** | 22 ms (22 ms to 25 ms) |  | 76 ms (70 ms to 115 ms) |  |
| Shell | shfmt 3.15.0 + ShellCheck 0.12.0 | 5.7 s (5.6 s to 5.8 s) | 253× | 9.4 s (9.3 s to 9.4 s) | 123× |
| CSS | **xfmt** | 25 ms (23 ms to 33 ms) |  | 79 ms (70 ms to 257 ms) |  |
| CSS | Biome 2.6.11 | 163 ms (156 ms to 208 ms) | 6.6× | 189 ms (174 ms to 314 ms) | 2.4× |
| CSS | oxfmt 0.84.0 + Stylelint 18.2.0 | 3.7 s (3.7 s to 3.8 s) | 150× | 5.0 s (4.9 s to 5.4 s) | 63× |
| CSS | Prettier 3.10.3 + Stylelint 18.2.0 | 8.1 s (8.0 s to 8.3 s) | 328× | 10.4 s (10.4 s to 10.8 s) | 133× |
<!-- end of benchmark table -->

## Method


Times are medians, with the fastest and slowest run in brackets. Each tool uses its default rules and threads and no cache, and the tools take turns. Formatters use a line width of 100. Pairs run one after the other. Pairs with Black, Prettier, Stylelint, yamlfmt, clang-format, gofmt or shfmt ran 3 times, and the rest 15 times. Other programs were running on the machine.

Every language uses 1,500 real files, except Rust, C and Go. Their linters only take code that compiles, so Rust uses xfmt's own source, with its dependencies already compiled, and C uses 320 source files and their headers from AWS-LC. Go uses the source of golangci-lint without its tests, with the indentation removed for the first run. ShellCheck runs on 15 files at a time, as it has no threads. CSS leaves out minified files, with lines of 5,000 characters or more, because one of them took Biome past the 4 GB of memory that each tool may use. clang-tidy has no default checks, so it runs its `bugprone` ones.

xfmt fixes some lint findings as it runs. Ruff, Biome, oxlint and ESLint do the same here.

The linters don't check the same things. Clippy and golangci-lint check types as well, which xfmt doesn't do. oxfmt and Prettier have no linter for JSON.

xfmt also compares the files of a repository with each other, which makes a full run slower. The 1,500 files are picked at random from many projects, so most of their imports lead nowhere, and that makes xfmt slower here than in a real project.

`scripts/benchmark.py` runs the benchmark and `scripts/benchmark_chart.py` redraws the chart and this table. Both are in [the repository](https://github.com/Harville-Labs/xfmt/tree/main/scripts).
