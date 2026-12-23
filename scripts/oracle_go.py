"""Compares xfmt's Go formatting with gofmt's over a tree of files.

Usage: uv run --no-project --python 3.13 python scripts/oracle_go.py CORPUS WORK \
    --guard GUARD [--damage KIND] [--sample N] [--seed N] [--show N] [--only TEXT]

GUARD runs a command under a memory limit. WORK keeps gofmt's output by file content, and xfmt's.
KIND is one of the ways that `damage_go.go` spoils the layout of a file. CORPUS stays as it is, and
the damaged copies go to WORK.
"""

import argparse
import hashlib
import os
import pathlib
import random
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor

from oracle_config import compare
from oracle_typescript import FAILED, WORKERS, batches, guarded

os.environ["GOMAXPROCS"] = "2"
ROUNDS = 8
SCRIPTS = pathlib.Path(__file__).parent


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    """Formats sources the cache lacks. The program names each file that it can't read."""
    folder = options.work / "scratch" / files[0].name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    names = [f"{index}.go" for index in range(len(files))]
    for name, file in zip(names, files, strict=True):
        (folder / name).write_bytes(file.read_bytes())
    result = guarded(options, ["gofmt", "-w", *names], cwd=folder)
    if result.returncode in (124, 137):
        if len(files) == 1:
            (options.work / "oracle" / files[0].name).write_bytes(FAILED)
            return
        middle = len(files) // 2
        fill_cache(options, files[:middle])
        fill_cache(options, files[middle:])
        return
    failed = set(re.findall(r"^(\d+\.go):\d+:\d+: ", result.stderr, re.MULTILINE))
    for name, file in zip(names, files, strict=True):
        output = FAILED if name in failed else (folder / name).read_bytes()
        (options.work / "oracle" / file.name).write_bytes(output)
    shutil.rmtree(folder)


def build(options: argparse.Namespace, name: str) -> pathlib.Path:
    binary = options.work.parent / "bin" / name
    source = SCRIPTS / f"{name}.go"
    if not binary.exists() or binary.stat().st_mtime < source.stat().st_mtime:
        subprocess.run(["go", "build", "-p", "2", "-o", binary, source], check=True)
    return binary


def run_batches(options: argparse.Namespace, command: list, lines: list[str]) -> dict[str, str]:
    """Runs a checker that prints a status and a name for each line, `NAME BEFORE AFTER`."""

    def run(batch: list[str]) -> list[str]:
        result = guarded(options, command, input="\n".join(batch))
        if result.returncode == 0:
            return result.stdout.splitlines()
        if len(batch) == 1:
            return [f"checker failed\t{batch[0].split(chr(9))[0]}"]
        middle = len(batch) // 2
        return run(batch[:middle]) + run(batch[middle:])

    statuses = {}
    with ThreadPoolExecutor(WORKERS) as pool:
        for found in pool.map(run, batches(lines)):
            statuses |= dict(reversed(line.split("\t")) for line in found)
    return statuses


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Checks every changed file, remembering the pairs that were found to be the same."""
    known = options.work / "meanings"
    seen = set(known.read_text().split("\n")) if known.exists() else set()
    checker = build(options, "meaning_go")
    version = checker.read_bytes()
    prefix = hashlib.sha256(version).digest()
    statuses, pending, digests = {}, [], {}
    for file in files:
        before, after = options.corpus / file, options.work / "hug" / file
        old, new = before.read_bytes(), after.read_bytes()
        digests[file] = hashlib.sha256(prefix + old + b"\0" + new).hexdigest()
        if old == new or digests[file] in seen:
            statuses[file] = "same"
        else:
            pending.append(f"{file}\t{before}\t{after}")
    statuses |= run_batches(options, [checker], pending)
    seen |= {digests[file] for file, status in statuses.items() if status == "same"}
    known.write_text("\n".join(sorted(seen)))
    return statuses


def damage(options: argparse.Namespace) -> None:
    """Writes a damaged copy of each file, and makes those the corpus."""
    files = sorted(str(path.relative_to(options.corpus)) for path in options.corpus.rglob("*.go"))
    files = [file for file in files if options.only in file]
    if options.sample and options.sample < len(files):
        files = random.Random(options.seed).sample(files, options.sample)
    target = options.work / "damaged"
    shutil.rmtree(target, ignore_errors=True)
    lines = []
    for file in files:
        (target / file).parent.mkdir(parents=True, exist_ok=True)
        lines.append(f"{file}\t{options.corpus / file}\t{target / file}")
    statuses = run_batches(options, [build(options, "damage_go"), options.damage], lines)
    skipped = sum(status != "damaged" for status in statuses.values())
    print(f"damaged: {len(statuses) - skipped}, not valid Go: {skipped}")
    options.corpus = target


def settles(options: argparse.Namespace, file: str) -> bool:
    """Whether gofmt ends up with xfmt's output when it formats its own again and again."""
    ours, text = ((options.work / side / file).read_text() for side in ("ours", "expected"))
    for _ in range(ROUNDS):
        result = guarded(options, ["gofmt"], input=text)
        if result.stdout == text or result.returncode != 0:
            break
        text = result.stdout
    return text == ours


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--damage")
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    if options.damage:
        damage(options)
    compare(options, "gofmt", {".go"}, fill_cache, meanings)
    mismatched = (options.work / "mismatched").read_text().split()
    others = [file for file in mismatched if not settles(options, file)]
    print(
        f"more files that gofmt formats the same way after some rounds: {len(mismatched) - len(others)}"
    )
    print("".join(f"  {file}\n" for file in others[: options.show]), end="")


if __name__ == "__main__":
    main()
