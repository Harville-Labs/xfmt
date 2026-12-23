"""Compares xfmt with other formatters at several indentations and line widths.

Usage: uv run --no-project --python 3.13 python -I scripts/oracle_settings.py LANGUAGE CORPUS WORK \
    [--ruff RUFF] [--modules MODULES] [--sample N] [--seed N] [--settings INDENT/LINE ...]

LANGUAGE is rust, python, typescript, css, json or yaml. Rust is compared with rustfmt, Python with
RUFF, and the rest with the Prettier in MODULES. WORK is emptied for each setting and keeps the last
one: `theirs` and `ours`.
"""

import argparse
import os
import pathlib
import random
import re
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from guarded import GUARD, run_guarded
from oracle import changed_lines, percent

SUFFIXES = {
    "rust": [".rs"],
    "python": [".py"],
    "typescript": [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"],
    "css": [".css"],
    "json": [".json"],
    "yaml": [".yaml", ".yml"],
}
SETTINGS = ["usual/100", "usual/80", "usual/120", "2/100", "3/100", "4/100", "8/100"]
MOST_BYTES = 200_000
BATCH = 50
MARKER = b"\n\n\n\n"


def command(options: argparse.Namespace, indent: int, line: int) -> list:
    match options.language:
        case "rust":
            config = f"max_width={line},tab_spaces={indent}"
            return ["rustfmt", "--edition=2024", "--style-edition=2024", "--config", config]
        case "python":
            settings = [f"--line-length={line}", "--config", f"indent-width={indent}"]
            return [options.ruff, "format", "--isolated", "--no-cache", *settings]
    prettier = options.modules / "prettier/bin/prettier.cjs"
    settings = [f"--print-width={line}", f"--tab-width={indent}", "--log-level=error"]
    if options.language in ("css", "json"):
        settings.append("--trailing-comma=none")
    ignored = ["--no-config", "--no-editorconfig", f"--ignore-path={os.devnull}"]
    node = ["node", "--max-old-space-size=1000"]
    return [*node, prettier, "--write", *settings, *ignored]


def ask(options: argparse.Namespace, files: list[str], indent: int, line: int) -> list[str]:
    """Writes the oracle's output to `theirs`. Returns the files that it could format."""
    folder = options.work / "theirs"
    shutil.rmtree(folder, ignore_errors=True)
    guard = [GUARD, "--gb", "1.5", "--seconds", "60", "--"]
    marker = b"" if options.language == "yaml" else MARKER
    formatted = []
    for start in range(0, len(files), BATCH):
        batch = files[start : start + BATCH]
        for file in batch:
            (folder / file).parent.mkdir(parents=True, exist_ok=True)
            (folder / file).write_bytes((options.corpus / file).read_bytes() + marker)
        refused = set()
        if options.language == "rust":
            for file in batch:
                run = [*guard, *command(options, indent, line)]
                text = (folder / file).read_bytes()
                (folder / file).write_bytes(
                    subprocess.run(run, input=text, capture_output=True, check=False).stdout
                )
        else:
            run = [*guard, *command(options, indent, line), *batch]
            result = subprocess.run(run, cwd=folder, capture_output=True, text=True, check=False)
            refused = set(re.findall(r"^\[error\] ([^\s:]+): ", result.stderr, re.MULTILINE))
        for file in batch:
            text = (folder / file).read_bytes()
            if file not in refused and text and not (marker and text.endswith(marker)):
                formatted.append(file)
            else:
                (folder / file).unlink()
    return formatted


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("language", choices=SUFFIXES)
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--ruff", type=pathlib.Path)
    parser.add_argument("--modules", type=pathlib.Path)
    parser.add_argument("--sample", type=int, default=200)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--settings", nargs="+", default=SETTINGS)
    options = parser.parse_args()
    for name in ("corpus", "work", "ruff", "modules"):
        path = getattr(options, name)
        setattr(options, name, path and path.resolve())

    build = ["cargo", "build", "--quiet", "-j2", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    files = sorted(
        str(path.relative_to(options.corpus))
        for path in options.corpus.rglob("*")
        if path.suffix in SUFFIXES[options.language] and path.stat().st_size <= MOST_BYTES
    )
    files = random.Random(options.seed).sample(files, min(options.sample, len(files)))
    usual = 4 if options.language in ("rust", "python") else 2
    for setting in options.settings:
        indent, line = setting.replace("usual", str(usual)).split("/")
        formatted = ask(options, files, int(indent), int(line))
        ours = options.work / "ours"
        shutil.rmtree(ours, ignore_errors=True)
        binary = ROOT / "target/oracle/examples/format_tree"
        run = [binary, options.corpus, ours, "oracle", "1", line, indent]
        statuses = run_guarded(run, formatted, BATCH)
        compared = [file for file in formatted if not statuses[file].startswith("unformattable")]
        for file in set(formatted) - set(compared):
            (options.work / "theirs" / file).unlink()
            (ours / file).unlink(missing_ok=True)
        texts = {file: (options.work / "theirs" / file).read_bytes() for file in compared}
        for file, text in texts.items():
            (options.work / "theirs" / file).write_bytes(text.replace(b"\r\n", b"\n"))
        same = [
            f
            for f, text in texts.items()
            if text.replace(b"\r\n", b"\n") == (ours / f).read_bytes()
        ]
        lines = sum(text.count(b"\n") for text in texts.values())
        matching = percent(lines - changed_lines(options.work, "ours", "theirs"), lines)
        others = {file for file in compared if statuses[file] != "ok"}
        print(
            f"{options.language} {indent}/{line}: identical {percent(len(same), len(compared))}, "
            f"lines {matching}, not stable: {len(others)}",
            flush=True,
        )


if __name__ == "__main__":
    main()
