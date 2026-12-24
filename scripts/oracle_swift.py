"""Compares xfmt's Swift formatting with swift-format's over a tree of files.

Usage: uv run --no-project --python 3.13 python scripts/oracle_swift.py CORPUS WORK \
    --guard GUARD [--layout-only] [--sample N] [--seed N] [--show N] [--only TEXT]

GUARD runs a command under a memory limit. WORK keeps swift-format's output by file content, and
xfmt's. With `--layout-only`, swift-format lays out the code and rewrites none of it. The meaning
of every file is checked by `scripts/swift_meaning`, which has to be built first:

    swift build -c release -j 2 --package-path scripts/swift_meaning --scratch-path WORK/meaning
"""

import argparse
import json
import pathlib
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor

from oracle_config import compare
from oracle_typescript import FAILED, WORKERS, batches, guarded


def configuration(options: argparse.Namespace) -> pathlib.Path:
    dump = subprocess.run(
        ["swift-format", "dump-configuration"], capture_output=True, text=True, check=True
    )
    settings = json.loads(dump.stdout)
    if options.layout_only:
        settings["rules"] = dict.fromkeys(settings["rules"], False)
    path = options.work / "swift-format.json"
    path.write_text(json.dumps(settings))
    return path


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    """Formats sources the cache lacks. The program names each file that it can't read."""
    folder = options.work / "scratch" / files[0].name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    names = [f"{index}.swift" for index in range(len(files))]
    for name, file in zip(names, files, strict=True):
        (folder / name).write_bytes(file.read_bytes())
    command = ["swift-format", "format", "--in-place", "--configuration", options.settings]
    result = guarded(options, [*command, *names], cwd=folder)
    failed = set(re.findall(r"(\d+\.swift):\d+:\d+: error", result.stderr))
    if result.returncode != 0 and not failed:
        if len(files) == 1:
            (options.work / "oracle" / files[0].name).write_bytes(FAILED)
            return
        middle = len(files) // 2
        fill_cache(options, files[:middle])
        fill_cache(options, files[middle:])
        return
    for name, file in zip(names, files, strict=True):
        output = FAILED if name in failed else (folder / name).read_bytes()
        (options.work / "oracle" / file.name).write_bytes(output)
    shutil.rmtree(folder)


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Asks SwiftSyntax whether each changed file still has the same syntax and comments."""
    checker = options.work / "meaning/release/swift_meaning"
    if not checker.exists():
        return dict.fromkeys(files, "meaning not checked")
    statuses, lines = {}, []
    for file in files:
        before, after = options.corpus / file, options.work / "hug" / file
        if before.read_bytes() == after.read_bytes():
            statuses[file] = "same"
        else:
            lines.append(f"{file}\t{before}\t{after}")

    def run(batch: list[str]) -> list[str]:
        result = guarded(options, [checker], input="\n".join(batch))
        if result.returncode == 0:
            return result.stdout.splitlines()
        if len(batch) == 1:
            return [f"checker failed\t{batch[0].split(chr(9))[0]}"]
        middle = len(batch) // 2
        return run(batch[:middle]) + run(batch[middle:])

    with ThreadPoolExecutor(WORKERS) as pool:
        for found in pool.map(run, batches(lines)):
            statuses |= dict(reversed(line.split("\t")) for line in found)
    return statuses


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--layout-only", action="store_true")
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    options.work.mkdir(parents=True, exist_ok=True)
    options.settings = configuration(options)
    compare(options, "swift-format", {".swift"}, fill_cache, meanings)


if __name__ == "__main__":
    main()
