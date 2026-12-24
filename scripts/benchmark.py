"""Times linting plus formatting with xfmt and with the leading tools, and saves them as JSON.

usage: benchmark.py CORPORA TOOLS WORK [--files N] [--rounds N] [--only LANGUAGE]

CORPORA holds one or two folders of source files per language, such as `yaml` and `yaml-extra`. TOOLS
holds `node_modules/.bin`, `py/bin`, `go`, `eslint.config.mjs`
and `stylelint.json`. Every tool lints and formats a fresh copy of the same files in place, with its
default rules and number of threads, and the tools take turns in each round. Ruff prints one line
per finding, as xfmt does, because its default output takes longer to print than to compute. A formatter that does
not lint runs together with the linter it is usually paired with. "first" is code as it was
published. "again" is code the same tool has already formatted.

Clippy only lints projects that compile, so Rust uses this repository, reformatted to another style
for "first". Its dependencies are compiled before the clock starts. clang-tidy has the same limit, so C
uses the library in CORPORA/c-project: aws-lc's `crypto` and `include` folders, without the C files
that don't compile alone. golangci-lint has it too, so Go uses the project in CORPORA/go-project:
golangci-lint's own source without its tests, and without indentation for "first". clang-format,
clang-tidy and run-clang-tidy come from PATH.
"""

import argparse
import datetime
import json
import os
import pathlib
import random
import re
import shutil
import statistics
import subprocess
import sys
import tomllib

from guarded import GUARD

ROOT = pathlib.Path(__file__).parent.parent
RESULTS = ROOT / "docs/benchmark.json"
SIZES = range(1_000, 200_000)
SEED = 2026
FOLDER_SIZE = 15
SLOW = {
    "Black + Flake8": 3,
    "Prettier + ESLint": 3,
    "Prettier + yamllint": 3,
    "yamlfmt + yamllint": 3,
    "clang-format + clang-tidy": 3,
    "gofmt + golangci-lint": 3,
    "Prettier": 3,
    "Prettier + Stylelint": 3,
    "oxfmt + Stylelint": 3,
    "shfmt + ShellCheck": 3,
}
UNTOUCHED = (b"DO NOT EDIT", b"@generated", b"ENC[AES256_GCM", b"\nsops:")
TEMPLATE = b"{{"
SCHEMA = b"$schema"
LONGEST_CSS_LINE = 5_000
PROGRAMS = {"Clippy": "cargo-clippy", "gofmt": "go"}
STOPWATCH = """
import subprocess, sys, time
quiet = subprocess.DEVNULL
started = time.perf_counter()
subprocess.run(["sh", "-c", sys.argv[1]], stdout=quiet, stderr=quiet)
print(time.perf_counter() - started)
"""
LANGUAGES = {
    "python": ("Python", (".py",)),
    "typescript": ("TypeScript and JavaScript", (".ts", ".tsx", ".js", ".jsx", ".mjs")),
    "rust": ("Rust", (".rs",)),
    "yaml": ("YAML", (".yaml", ".yml")),
    "toml": ("TOML", (".toml",)),
    "c": ("C", (".c", ".h")),
    "go": ("Go", (".go",)),
    "json": ("JSON", (".json",)),
    "css": ("CSS", (".css",)),
    "shell": ("Shell", (".sh",)),
}
C_FLAGS = ["-Iinclude", "-I.", "-D_DARWIN_C_SOURCE"]


def commands(tools: pathlib.Path) -> dict[str, dict[str, str]]:
    node, python = tools / "node_modules/.bin", tools / "py/bin"
    xfmt = f"{ROOT}/target/release/xfmt ."
    ruff_check = f"{python}/ruff check --fix --isolated --no-cache --output-format=concise ."
    ruff_format = f"{python}/ruff format --isolated --no-cache --line-length=100 ."
    black = f"{python}/black --no-cache --line-length=100 --config=/dev/null ."
    flake8 = f"{python}/flake8 --isolated --max-line-length=100 ."
    prettier = f"{node}/prettier --write --no-config --print-width=100 ."
    eslint = f"{node}/eslint --fix --config {tools}/eslint.config.mjs ."
    yamllint = f"{python}/yamllint -d default ."
    clang_format = (
        "find . -name '*.[ch]' -size -200k -print0 | xargs -0 -n 10 -P 15 "
        "clang-format -i --style='{ColumnLimit: 100, SortIncludes: Never}'"
    )
    stylelint = f"{node}/stylelint --fix --config {tools}/stylelint.json '**/*.css'"
    shellcheck = f"find . -name '*.sh' -print0 | xargs -0 -n 20 -P 15 {python}/shellcheck"
    golangci = f"GOLANGCI_LINT_CACHE=$(mktemp -d) {tools}/go/golangci-lint run --no-config ./..."
    biome = f"{node}/biome check --write --line-width=100 --indent-style=space ."
    return {
        "python": {
            "xfmt": xfmt,
            "Ruff": f"{ruff_check}; {ruff_format}",
            "Black + Flake8": f"{black}; {flake8}",
        },
        "typescript": {
            "xfmt": xfmt,
            "oxfmt + oxlint": f"{node}/oxfmt --write .; {node}/oxlint --fix .",
            "Biome": biome,
            "Prettier + ESLint": f"{prettier}; {eslint}",
        },
        "rust": {
            "xfmt": xfmt,
            "rustfmt + Clippy": "cargo fmt --all; cargo clippy --workspace --offline",
        },
        "yaml": {
            "xfmt": xfmt,
            "yamlfmt + yamllint": f"{tools}/go/yamlfmt -no_global_conf .; {yamllint}",
            "Prettier + yamllint": f"{prettier}; {yamllint}",
        },
        "toml": {
            "xfmt": xfmt,
            "Taplo": f"{python}/taplo format --no-auto-config -o column_width=100; "
            f"{python}/taplo lint --no-auto-config --no-schema",
            "Tombi": f"{python}/tombi format --offline .; {python}/tombi lint --offline .",
        },
        "c": {
            "xfmt": xfmt,
            "clang-format + clang-tidy": f"{clang_format}; "
            "run-clang-tidy -quiet -checks='-*,bugprone-*'",
        },
        "go": {"xfmt": xfmt, "gofmt + golangci-lint": f"gofmt -w .; {golangci}"},
        "json": {
            "xfmt": xfmt,
            "oxfmt": f"{node}/oxfmt --write .",
            "Biome": biome,
            "Prettier": prettier,
        },
        "css": {
            "xfmt": xfmt,
            "Biome": biome,
            "oxfmt + Stylelint": f"{node}/oxfmt --write .; {stylelint}",
            "Prettier + Stylelint": f"{prettier}; {stylelint}",
        },
        "shell": {
            "xfmt": xfmt,
            "shfmt + ShellCheck": f"{python}/shfmt -i 2 -w .; {shellcheck}",
        },
    }


def versions(tools: pathlib.Path, name: str) -> str:
    folders = [tools / "node_modules/.bin", tools / "py/bin", tools / "go"]
    path = os.pathsep.join([*map(str, folders), os.environ["PATH"]])
    found = []
    for tool in name.split(" + "):
        program = shutil.which(PROGRAMS.get(tool, tool.lower()), path=path)
        asked = "version" if program.endswith("/go") else "--version"
        text = subprocess.run([program, asked], capture_output=True, text=True, check=True).stdout
        found.append(f"{tool} {re.search(r'[0-9]+[.][0-9]+[.][0-9]+', text)[0]}")
    return " + ".join(found)


def is_valid_toml(text: bytes) -> bool:
    try:
        tomllib.loads(text.decode())
    except (tomllib.TOMLDecodeError, UnicodeDecodeError):
        return False
    return True


def sample(corpora: list, suffixes: tuple, count: int, folder: pathlib.Path) -> None:
    def is_usable(file: pathlib.Path) -> bool:
        if file.suffix not in suffixes or not file.is_file() or file.stat().st_size not in SIZES:
            return False
        text = file.read_bytes()
        if any(marker in text for marker in UNTOUCHED):
            return False
        if file.suffix == ".css":
            return max(map(len, text.split(b"\n"))) < LONGEST_CSS_LINE
        if file.suffix == ".toml":
            return SCHEMA not in text and is_valid_toml(text)
        return file.suffix not in LANGUAGES["yaml"][1] or TEMPLATE not in text

    files = sorted(file for corpus in corpora for file in corpus.rglob("*"))
    random.Random(SEED).shuffle(files)
    copied = 0
    for file in files:
        if copied == count:
            break
        if is_usable(file):
            inside = folder / f"d{copied // FOLDER_SIZE:03}"
            inside.mkdir(exist_ok=True)
            shutil.copy(file, inside / f"f{copied:05}{file.suffix}")
            copied += 1


def environment(folder: pathlib.Path) -> dict[str, str]:
    sdk = subprocess.run(
        ["xcrun", "--show-sdk-path"], capture_output=True, text=True, check=True
    ).stdout
    target = str(folder.parent / "target")
    return {**os.environ, "CARGO_TARGET_DIR": target, "SDKROOT": sdk.strip(), "GOPROXY": "off"}


def library(source: pathlib.Path, folder: pathlib.Path) -> None:
    """Copies a C library and lists how to compile it from the folder the tools run in."""
    shutil.copytree(source, folder, dirs_exist_ok=True)
    entries = [
        {
            "directory": str(folder.parent / "run"),
            "file": str(file.relative_to(folder)),
            "arguments": ["clang", *C_FLAGS, "-c", str(file.relative_to(folder))],
        }
        for file in sorted(folder.rglob("*.c"))
    ]
    (folder / "compile_commands.json").write_text(json.dumps(entries))


def project(folder: pathlib.Path) -> None:
    """Copies this repository's Rust code in a style that neither xfmt nor rustfmt keeps."""
    listed = ["git", "ls-files", "crates", "src", "tests", "Cargo.toml", "Cargo.lock", "LICENSE"]
    names = subprocess.run(listed, cwd=ROOT, capture_output=True, text=True, check=True).stdout
    for name in names.split():
        if not name.startswith("scripts/"):
            (folder / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, folder / name)
    style = ["cargo", "fmt", "--all", "--", "--config", "max_width=70,hard_tabs=true"]
    warm = ["cargo", "clippy", "--workspace", "--offline", "-q"]
    for command in (style, warm):
        subprocess.run(command, cwd=folder, env=environment(folder), check=True)


def module(source: pathlib.Path, folder: pathlib.Path) -> None:
    """Copies a Go project without its indentation. Files with raw strings or comments keep it."""
    left_out = shutil.ignore_patterns("testdata", "test", "*_test.go", ".git*", ".golangci*")
    shutil.copytree(source, folder, dirs_exist_ok=True, ignore=left_out)
    for file in folder.rglob("*.go"):
        text = file.read_text()
        if "`" not in text and "/*" not in text:
            file.write_text(re.sub(r"(?m)^\t+", "", text))
    subprocess.run(
        ["go", "vet", "./..."],
        cwd=folder,
        env=environment(folder),
        capture_output=True,
        check=False,
    )


def copy(source: pathlib.Path, target: pathlib.Path) -> None:
    shutil.rmtree(target, ignore_errors=True)
    subprocess.run(["cp", "-Rc", source, target], check=True)


def time_once(command: str, folder: pathlib.Path) -> float:
    """Marks Rust files as new first, or Cargo would replay its last answer instead of linting."""
    for file in folder.rglob("*.rs"):
        file.touch()
    guard = [GUARD, "--gb", "4", "--seconds", "60", "--"]
    watched = [*guard, sys.executable, "-c", STOPWATCH, command]
    done = subprocess.run(
        watched, cwd=folder, env=environment(folder), capture_output=True, text=True
    )
    if done.returncode != 0:
        sys.exit(f"{command} was stopped: {done.stderr}")
    return float(done.stdout)


def changed(before: pathlib.Path, after: pathlib.Path) -> int:
    files = [file.relative_to(before) for file in before.rglob("*") if file.is_file()]
    return sum((before / file).read_bytes() != (after / file).read_bytes() for file in files)


def measure(name: str, options: argparse.Namespace) -> dict:
    label, suffixes = LANGUAGES[name]
    tools = commands(options.tools.resolve())[name]
    work = options.work.resolve() / name
    source, folder = work / "source", work / "run"
    shutil.rmtree(source, ignore_errors=True)
    source.mkdir(parents=True)
    if name == "rust":
        project(source)
    elif name == "c":
        library(options.corpora / "c-project", source)
    elif name == "go":
        module(options.corpora / "go-project", source)
    else:
        sample(
            [options.corpora / name, options.corpora / f"{name}-extra"],
            suffixes,
            options.files,
            source,
        )
    files = [file for file in source.rglob("*") if file.suffix in suffixes]
    times = {tool: {"first": [], "again": []} for tool in tools}
    rewritten = {}
    for turn in range(options.rounds + 1):
        is_warmup = turn == 0
        order = [
            tool for tool in tools if tool not in SLOW or (not is_warmup and turn <= SLOW[tool])
        ]
        random.Random(turn).shuffle(order)
        for tool in order:
            copy(source, folder)
            first = time_once(tools[tool], folder)
            rewritten[tool] = changed(source, folder)
            again = time_once(tools[tool], folder)
            if not is_warmup:
                times[tool]["first"].append(first)
                times[tool]["again"].append(again)
    results = {}
    for tool, runs in times.items():
        found = "" if tool == "xfmt" else versions(options.tools.resolve(), tool)
        results[tool] = {
            "version": found,
            "runs": len(runs["first"]),
            "rewritten": rewritten[tool],
            **{
                case: {"median": statistics.median(all), "low": min(all), "high": max(all)}
                for case, all in runs.items()
            },
        }
        print(tool, json.dumps(results[tool]), flush=True)
    megabytes = sum(file.stat().st_size for file in files) / 1e6
    return {"label": label, "files": len(files), "megabytes": megabytes, "tools": results}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("corpora", type=pathlib.Path)
    parser.add_argument("tools", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--files", type=int, default=1_500)
    parser.add_argument("--rounds", type=int, default=15)
    parser.add_argument("--only", choices=LANGUAGES)
    options = parser.parse_args()
    saved = json.loads(RESULTS.read_text()) if RESULTS.exists() else {"languages": {}}
    chip = subprocess.run(
        ["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True, check=True
    )
    saved["machine"] = f"{chip.stdout.strip()}, {os.cpu_count()} cores"
    saved["date"] = datetime.date.today().isoformat()
    print("load before:", os.getloadavg())
    for name in [options.only] if options.only else LANGUAGES:
        saved["languages"][name] = measure(name, options)
    print("load after:", os.getloadavg())
    RESULTS.write_text(json.dumps(saved, indent=2) + "\n")


main()
