"""Times xfmt and the leading formatters on the same real files and saves the results as JSON.

usage: uv run --no-project scripts/benchmark.py CORPORA TOOLS WORK [--files N] [--rounds N] [--only LANGUAGE]

CORPORA holds a folder of source files per language. TOOLS holds `node_modules/.bin` and `py/bin`.
Every tool formats a fresh copy of the same files in place, with its default number of threads, and
the tools take turns in each round. rustfmt has no threads, so it gets one process per core. xfmt
also lints, which the other tools do not. "first" is code as it was
published. "again" is code the same tool has already formatted.
"""

import argparse
import datetime
import json
import os
import pathlib
import random
import shutil
import statistics
import subprocess
import sys

from guarded import GUARD

ROOT = pathlib.Path(__file__).parent.parent
RESULTS = ROOT / "docs/benchmark.json"
CORES = os.cpu_count()
SIZES = range(1_000, 200_000)
SEED = 2026
FOLDER_SIZE = 15
SLOW = {"Black": 3, "Prettier": 3}
GENERATED = (b"DO NOT EDIT", b"@generated")
STOPWATCH = """
import subprocess, sys, time
quiet = subprocess.DEVNULL
started = time.perf_counter()
code = subprocess.run(sys.argv[1:], stdout=quiet, stderr=quiet).returncode
print(time.perf_counter() - started, code)
"""
LANGUAGES = {
    "python": ("Python", (".py",)),
    "typescript": ("TypeScript and JavaScript", (".ts", ".tsx", ".js", ".jsx", ".mjs")),
    "rust": ("Rust", (".rs",)),
}


def commands(tools: pathlib.Path) -> dict[str, dict[str, list]]:
    node, python = tools / "node_modules/.bin", tools / "py/bin"
    xfmt = [ROOT / "target/release/xfmt", "."]
    rustfmt = (
        "rustfmt --edition 2021 --config max_width=100,skip_children=true,unstable_features=true"
    )
    return {
        "python": {
            "xfmt": xfmt,
            "Ruff": [
                python / "ruff",
                "format",
                "--isolated",
                "--no-cache",
                "--line-length=100",
                ".",
            ],
            "Black": [
                python / "black",
                "--no-cache",
                "--line-length=100",
                "--config=/dev/null",
                ".",
            ],
        },
        "typescript": {
            "xfmt": xfmt,
            "oxfmt": [node / "oxfmt", "--write", "."],
            "Biome": [
                node / "biome",
                "format",
                "--write",
                "--line-width=100",
                "--indent-style=space",
                ".",
            ],
            "Prettier": [node / "prettier", "--write", "--no-config", "--print-width=100", "."],
        },
        "rust": {
            "xfmt": xfmt,
            "rustfmt": ["sh", "-c", f"ls */*.rs | xargs -n 30 -P {CORES} {rustfmt}"],
        },
    }


def version(command: list) -> str:
    program = "rustfmt" if command[0] == "sh" else command[0]
    text = subprocess.run([program, "--version"], capture_output=True, text=True).stdout
    return next(word.strip(",") for word in text.split() if word[0].isdigit())


def sample(corpus: pathlib.Path, suffixes: tuple, count: int, folder: pathlib.Path) -> int:
    def is_usable(file: pathlib.Path) -> bool:
        if file.suffix not in suffixes or not file.is_file() or file.stat().st_size not in SIZES:
            return False
        return not any(marker in file.read_bytes() for marker in GENERATED)

    files = sorted(corpus.rglob("*"))
    random.Random(SEED).shuffle(files)
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    chosen = []
    for file in files:
        if len(chosen) == count:
            break
        if is_usable(file):
            inside = folder / f"d{len(chosen) // FOLDER_SIZE:03}"
            inside.mkdir(exist_ok=True)
            chosen.append(file)
            shutil.copy(file, inside / f"f{len(chosen):05}{file.suffix}")
    return sum(file.stat().st_size for file in chosen)


def copy(source: pathlib.Path, target: pathlib.Path) -> None:
    shutil.rmtree(target, ignore_errors=True)
    subprocess.run(["cp", "-Rc", source, target], check=True)


def time_once(command: list, folder: pathlib.Path) -> float:
    guard = [GUARD, "--gb", "4", "--seconds", "60", "--", sys.executable, "-c", STOPWATCH]
    done = subprocess.run([*guard, *command], cwd=folder, capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(f"{command[0]} was stopped: {done.stderr}")
    return float(done.stdout.split()[0])


def changed(before: pathlib.Path, after: pathlib.Path) -> int:
    files = [file.relative_to(before) for file in before.glob("*/*")]
    return sum((before / file).read_bytes() != (after / file).read_bytes() for file in files)


def measure(name: str, options: argparse.Namespace) -> dict:
    label, suffixes = LANGUAGES[name]
    tools = commands(options.tools.resolve())[name]
    work = options.work.resolve() / name
    source, folder = work / "source", work / "run"
    size = sample(options.corpora / name, suffixes, options.files, source)
    times = {tool: {"first": [], "again": []} for tool in tools}
    rewritten = {}
    for turn in range(options.rounds + 1):
        order = list(tools)
        random.Random(turn).shuffle(order)
        for tool in order:
            if turn > SLOW.get(tool, options.rounds):
                continue
            copy(source, folder)
            first = time_once(tools[tool], folder)
            rewritten[tool] = changed(source, folder)
            again = time_once(tools[tool], folder)
            if turn > 0:
                times[tool]["first"].append(first)
                times[tool]["again"].append(again)
    results = {}
    for tool, runs in times.items():
        summary = {
            kind: {"median": statistics.median(all), "low": min(all), "high": max(all)}
            for kind, all in runs.items()
        }
        found = "" if tool == "xfmt" else version(tools[tool])
        results[tool] = {
            "version": found,
            "runs": len(runs["first"]),
            "rewritten": rewritten[tool],
            **summary,
        }
        print(f"{name} {tool} {found}: rewrote {rewritten[tool]} of {options.files}", end="")
        for kind, all in runs.items():
            print(
                f", {kind} {statistics.median(all):.3f} s ({min(all):.3f} to {max(all):.3f})",
                end="",
            )
        print(flush=True)
    return {"label": label, "files": options.files, "megabytes": size / 1e6, "tools": results}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("corpora", type=pathlib.Path)
    parser.add_argument("tools", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--files", type=int, default=2_000)
    parser.add_argument("--rounds", type=int, default=15)
    parser.add_argument("--only", choices=LANGUAGES)
    options = parser.parse_args()
    saved = json.loads(RESULTS.read_text()) if RESULTS.exists() else {"languages": {}}
    chip = subprocess.run(
        ["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True
    )
    saved["machine"] = f"{chip.stdout.strip()}, {CORES} cores"
    saved["date"] = datetime.date.today().isoformat()
    print("load before:", os.getloadavg())
    for name in [options.only] if options.only else LANGUAGES:
        saved["languages"][name] = measure(name, options)
    print("load after:", os.getloadavg())
    RESULTS.write_text(json.dumps(saved, indent=2) + "\n")


main()
