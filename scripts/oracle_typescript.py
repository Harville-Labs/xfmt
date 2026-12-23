"""Compares xfmt's TypeScript and JavaScript formatting with Biome's over a tree of files.

Usage: uv run --no-project --python 3.13 python scripts/oracle_typescript.py CORPUS WORK \
    --modules NODE_MODULES --guard GUARD [--sample N] [--seed N] [--show N] [--only TEXT]

NODE_MODULES holds Biome and the `typescript` package. GUARD runs a command under a memory limit.
WORK keeps Biome's output by file content, so it never formats the same source twice, and both of
xfmt's outputs: `ours` uses Biome's bracket layout, `hug` is what xfmt ships.
"""

import argparse
import hashlib
import json
import os
import pathlib
import random
import shutil
import subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

from oracle import ROOT, changed_lines, percent

EXTENSIONS = {".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs"}
BATCH = 200
WORKERS = 2
LARGEST = 1_000_000
BIOME = {
    "root": True,
    "files": {"maxSize": 10_000_000, "ignoreUnknown": True},
    "vcs": {"enabled": False},
    "assist": {"enabled": False},
    "linter": {"enabled": False},
    "formatter": {
        "enabled": True,
        "lineWidth": 100,
        "indentStyle": "space",
        "indentWidth": 2,
        "formatWithErrors": False,
    },
}
FAILED = b"\0failed"


def key(source: bytes, suffix: str) -> str:
    return hashlib.sha256(source).hexdigest() + suffix


def batches(items: list) -> list[list]:
    return [items[start : start + BATCH] for start in range(0, len(items), BATCH)]


def guarded(options: argparse.Namespace, command: list, **rest) -> subprocess.CompletedProcess:
    environment = {**os.environ, "BIOME_THREADS": "1"}
    guard = [options.guard, "--gb", "1.5", "--seconds", "60", "--"]
    settings = {"capture_output": True, "text": True, "env": environment, **rest}
    return subprocess.run([*guard, *command], check=False, **settings)


def run_checker(options: argparse.Namespace, command: list, batch: list[str]) -> list[str]:
    """Checks some files at once, and halves them if the checker fails, to find the one."""
    result = guarded(options, command, input="\n".join(batch))
    if result.returncode == 0:
        return result.stdout.splitlines()
    if len(batch) == 1:
        return [f"checker failed\t{batch[0].split(chr(9))[0]}"]
    middle = len(batch) // 2
    halves = batch[:middle], batch[middle:]
    return [line for half in halves for line in run_checker(options, command, half)]


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    """Formats sources the cache lacks. Biome reports failure by leaving a file as it was."""
    folder = options.work / "scratch" / files[0].name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    (folder / "biome.json").write_text(json.dumps(BIOME))
    marker = b"\n\n\n\n"
    for index, file in enumerate(files):
        (folder / f"{index}{file.suffix}").write_bytes(file.read_bytes() + marker)
    biome = options.modules / ".bin/biome"
    command = [biome, "format", "--write", "--max-diagnostics=none", "."]
    result = guarded(options, command, cwd=folder)
    if result.returncode in (124, 137):
        if len(files) == 1:
            (options.work / "oracle" / files[0].name).write_bytes(FAILED)
            return
        middle = len(files) // 2
        fill_cache(options, files[:middle])
        fill_cache(options, files[middle:])
        return
    for index, file in enumerate(files):
        output = (folder / f"{index}{file.suffix}").read_bytes()
        output = FAILED if output.endswith(marker) else output
        (options.work / "oracle" / file.name).write_bytes(output)
    shutil.rmtree(folder)


def biome(options: argparse.Namespace, sources: dict[str, bytes]) -> dict[str, bytes | None]:
    cache, pending = options.work / "oracle", options.work / "pending"
    cache.mkdir(exist_ok=True)
    shutil.rmtree(pending, ignore_errors=True)
    pending.mkdir()
    names = {file: key(source, pathlib.Path(file).suffix) for file, source in sources.items()}
    missing = {}
    for file, name in names.items():
        if not (cache / name).exists():
            (pending / name).write_bytes(sources[file])
            missing[name] = pending / name
    with ThreadPoolExecutor(WORKERS) as pool:
        list(pool.map(lambda batch: fill_cache(options, batch), batches([*missing.values()])))
    outputs = {file: (cache / name).read_bytes() for file, name in names.items()}
    return {file: None if text == FAILED else text for file, text in outputs.items()}


def run_xfmt(options: argparse.Namespace, files: list[str], name: str, style: str) -> dict:
    output = options.work / name
    shutil.rmtree(output, ignore_errors=True)
    binary = ROOT / "target/oracle/examples/format_tree"

    def run(batch: list[str]) -> dict[str, str]:
        command = [binary, options.corpus, output, style, "1"]
        result = guarded(options, command, input="\n".join(batch))
        if result.returncode != 0:
            if len(batch) == 1:
                return {batch[0]: "crashed"}
            middle = len(batch) // 2
            return run(batch[:middle]) | run(batch[middle:])
        lines = (line.split("\t") for line in result.stdout.splitlines())
        return {file: status for status, file in lines}

    statuses = {}
    with ThreadPoolExecutor(WORKERS) as pool:
        for found in pool.map(run, batches(files)):
            statuses |= found
    return statuses


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Checks every changed file, remembering the pairs that were found to be the same."""
    known = options.work / "meanings"
    seen = set(known.read_text().split("\n")) if known.exists() else set()
    checker = pathlib.Path(__file__).with_name("meaning.cjs")
    statuses, pending, digests = {}, [], {}
    for file in files:
        before, after = options.corpus / file, options.work / "hug" / file
        old, new = before.read_bytes(), after.read_bytes()
        digests[file] = hashlib.sha256(checker.read_bytes() + old + b"\0" + new).hexdigest()
        if old == new or digests[file] in seen:
            statuses[file] = "same"
        else:
            pending.append(f"{file}\t{before}\t{after}")

    def run(batch: list[str]) -> list[str]:
        command = ["node", "--max-old-space-size=1100", checker, options.modules]
        result = guarded(options, command, input="\n".join(batch))
        if result.returncode == 0:
            return result.stdout.splitlines()
        if len(batch) == 1:
            return [f"checker failed\t{batch[0].split(chr(9))[0]}"]
        middle = len(batch) // 2
        return run(batch[:middle]) + run(batch[middle:])

    with ThreadPoolExecutor(WORKERS) as pool:
        for lines in pool.map(run, batches(pending)):
            statuses |= {line.split("\t")[1]: line.split("\t")[0] for line in lines}
    seen |= {digests[file] for file, status in statuses.items() if status == "same"}
    known.write_text("\n".join(sorted(seen)))
    return statuses


def options_from_command_line() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--modules", type=pathlib.Path, required=True)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "modules", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    return options


def main() -> None:
    options = options_from_command_line()
    options.work.mkdir(parents=True, exist_ok=True)
    build = ["cargo", "build", "--quiet", "-j2", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    paths = (path for path in options.corpus.rglob("*") if path.suffix in EXTENSIONS)
    files = sorted(str(path.relative_to(options.corpus)) for path in paths if path.is_file())
    files = [file for file in files if options.only in file]
    if options.sample:
        files = random.Random(options.seed).sample(files, options.sample)

    sources = {file: (options.corpus / file).read_bytes() for file in files}
    comparable = {file: text for file, text in sources.items() if len(text) <= LARGEST}
    outputs = biome(options, comparable)
    ours = run_xfmt(options, files, "ours", "oracle")
    hug = run_xfmt(options, files, "hug", "hug")
    formattable = [file for file, text in outputs.items() if text is not None]
    expected_root = options.work / "expected"
    shutil.rmtree(expected_root, ignore_errors=True)
    identical, hugged, mismatched, total_lines = 0, 0, [], 0
    for file in formattable:
        expected = outputs[file] or b""
        target = expected_root / file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(expected)
        total_lines += expected.count(b"\n")
        if expected == (options.work / "ours" / file).read_bytes():
            identical += 1
            hugged += expected != (options.work / "hug" / file).read_bytes()
        else:
            mismatched.append(file)
    for file in set(files) - set(formattable):
        (options.work / "ours" / file).unlink()

    found = meanings(options, files)
    refused = {file: hug[file] for file in formattable if hug[file].startswith("unformattable")}
    count = len(formattable)
    print(f"files: {len(files)}, of which Biome formats {count}")
    print(f"larger than {LARGEST} bytes, so not compared: {len(files) - len(comparable)}")
    print(f"identical to Biome, apart from hugging: {percent(identical, count)}")
    print(f"  of those, changed by hugging: {hugged}")
    differing = changed_lines(options.work, "ours", "expected")
    print(f"lines matching: {percent(total_lines - differing, total_lines)}")
    print(f"unformattable: {percent(len(refused), count)}")
    for meaning, times in sorted(Counter(found.values()).items()):
        print(f"{meaning}: {times}")
    for name in ("unstable", "crashed"):
        bad = [file for file in files if name in (hug[file], ours[file])]
        print(f"{name}: {len(bad)}")
        print("".join(f"  {file}\n" for file in bad[: options.show]), end="")
    wrong = [file for file, meaning in found.items() if meaning not in ("same", "unparseable")]
    for file in wrong[: options.show]:
        print(f"  {found[file]}: {file}")
    reasons = Counter(status.split(": ", 1)[1] for status in refused.values())
    for reason, times in reasons.most_common(options.show):
        example = next(file for file, status in refused.items() if status.endswith(reason))
        print(f"  {times} x {reason}: {example}:{refused[example].split(':')[1]}")
    (options.work / "mismatched").write_text("\n".join(mismatched))


if __name__ == "__main__":
    main()
