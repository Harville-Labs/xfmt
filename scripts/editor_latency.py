"""Times how long `xfmt --lsp` takes from a change to its diagnostics, and to format.

Usage: uv run --no-project --python 3.13 python scripts/editor_latency.py XFMT FILE... [--runs N]

Each run types one character at a random place, or removes the last one, as an editor would.
"""

import argparse
import os
import pathlib
import random
import statistics
import tempfile
import time

from lsp_client import Editor, Text


def summary(seconds: list[float]) -> str:
    ranked = sorted(1000 * second for second in seconds)
    return (
        f"{statistics.median(ranked):.1f} ms, 95% within {ranked[int(len(ranked) * 0.95)]:.1f} ms"
    )


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("xfmt", type=pathlib.Path)
    parser.add_argument("files", type=pathlib.Path, nargs="+")
    parser.add_argument("--runs", type=int, default=100)
    options = parser.parse_args()
    print(f"load average {os.getloadavg()[0]:.1f}")
    for path in options.files:
        with tempfile.TemporaryDirectory() as folder:
            (pathlib.Path(folder) / path.name).touch()
            measure(options, path, pathlib.Path(folder))


def measure(options: argparse.Namespace, path: pathlib.Path, folder: pathlib.Path) -> None:
    chance = random.Random(1)
    editor = Editor(options.xfmt.resolve(), folder, "utf-16")
    text = Text(path.read_text(), "utf-16")
    editor.open(path.name, text.text)
    editor.diagnostics(path.name, 1)
    typed, formatted = [], []
    at = 0
    for version in range(2, options.runs + 2):
        is_typing = version % 2 == 0
        at = chance.randrange(len(text.text)) if is_typing else at
        span = {"start": text.position(at), "end": text.position(at + (not is_typing))}
        new = "x" if is_typing else ""
        text.replace(at, at + (not is_typing), new)
        started = time.perf_counter()
        editor.change(path.name, version, [{"range": span, "text": new}])
        editor.diagnostics(path.name, version)
        typed.append(time.perf_counter() - started)
        started = time.perf_counter()
        editor.format(path.name)
        formatted.append(time.perf_counter() - started)
    editor.quit()
    lines = text.text.count("\n")
    print(f"{path.name}, {lines} lines: diagnostics {summary(typed)}; format {summary(formatted)}")


if __name__ == "__main__":
    main()
