"""Compares xfmt's TOML formatting with Taplo's, and its YAML formatting with Prettier's.

Usage: uv run --no-project --python 3.13 python scripts/oracle_config.py toml|yaml CORPUS WORK \
    --tools TOOLS --guard GUARD [--sample N] [--seed N] [--show N] [--only TEXT]

TOOLS holds `venv`, with taplo, pyyaml and ruamel.yaml, and `node_modules`, with prettier and
js-yaml, which is stricter about indentation than the Python parsers. GUARD
runs a command under a memory limit. WORK keeps the oracle's output by file content, and both of
xfmt's outputs: `ours` has the oracle's layout, `hug` is what xfmt ships.
"""

import argparse
import hashlib
import os
import pathlib
import random
import re
import shutil
import subprocess
from collections import Counter
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor

from oracle import ROOT, changed_lines, percent
from oracle_typescript import FAILED, LARGEST, WORKERS, batches, guarded, key, run_xfmt

SUFFIXES = {"toml": {".toml"}, "yaml": {".yaml", ".yml"}}
ORACLES = {"toml": "Taplo", "yaml": "Prettier"}
PRETTIER = ["--parser", "yaml", "--print-width", "100", "--log-level", "error", "--write"]
MARKER = b"\n\n\n\n"


def oracle_command(options: argparse.Namespace, folder: pathlib.Path) -> list:
    names = sorted(path.name for path in folder.iterdir())
    if options.language == "toml":
        settings = ["-o", "column_width=100", "-o", "array_auto_collapse=false"]
        return [options.tools / "venv/bin/taplo", "format", "--no-auto-config", *settings, *names]
    prettier = options.tools / "node_modules/prettier/bin/prettier.cjs"
    ignored = ["--no-config", "--no-editorconfig", "--ignore-path", os.devnull]
    return ["node", "--max-old-space-size=1000", prettier, *PRETTIER, *ignored, *names]


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    """Formats sources the cache lacks.

    Taplo reports a failure by leaving the file as it was, so each gets blank lines to remove.
    Prettier names the file. Blank lines would change how it ends a `|` scalar.
    """
    folder = options.work / "scratch" / files[0].name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    marker = MARKER if options.language == "toml" else b""
    for index, file in enumerate(files):
        (folder / f"{index}{file.suffix}").write_bytes(file.read_bytes() + marker)
    result = guarded(options, oracle_command(options, folder), cwd=folder)
    if result.returncode in (124, 137):
        if len(files) == 1:
            (options.work / "oracle" / files[0].name).write_bytes(FAILED)
            return
        middle = len(files) // 2
        fill_cache(options, files[:middle])
        fill_cache(options, files[middle:])
        return
    failed = set(re.findall(r"^\[error\] (\S+): ", result.stderr, re.MULTILINE))
    for index, file in enumerate(files):
        name = f"{index}{file.suffix}"
        output = (folder / name).read_bytes()
        has_failed = name in failed or (marker and output.endswith(marker))
        output = FAILED if has_failed else output
        (options.work / "oracle" / file.name).write_bytes(output)
    shutil.rmtree(folder)


def oracle(
    options: argparse.Namespace, sources: dict[str, bytes], fill: Callable = fill_cache
) -> dict[str, bytes | None]:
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
        list(pool.map(lambda batch: fill(options, batch), batches([*missing.values()])))
    outputs = {file: (cache / name).read_bytes() for file, name in names.items()}
    return {file: None if text == FAILED else text for file, text in outputs.items()}


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Checks every changed file, remembering the pairs that were found to be the same."""
    known = options.work / "meanings"
    seen = set(known.read_text().split("\n")) if known.exists() else set()
    scripts = pathlib.Path(__file__).parent
    python = [options.tools / "venv/bin/python", "-I", scripts / "meaning_config.py"]
    node = ["node", "--max-old-space-size=1000", scripts / "meaning_yaml.cjs"]
    checkers = [[*python, options.language]]
    if options.language == "yaml":
        checkers.append([*node, options.tools / "node_modules"])
    versions = b"".join(path.read_bytes() for path in (python[-1], node[-1]))
    statuses, pending, digests = {}, [], {}
    for file in files:
        before, after = options.corpus / file, options.work / "hug" / file
        old, new = before.read_bytes(), after.read_bytes()
        digests[file] = hashlib.sha256(versions + old + b"\0" + new).hexdigest()
        if old == new or digests[file] in seen:
            statuses[file] = "same"
        else:
            pending.append(f"{file}\t{before}\t{after}")

    def run(command: list, batch: list[str]) -> list[str]:
        result = guarded(options, command, input="\n".join(batch))
        if result.returncode == 0:
            return result.stdout.splitlines()
        if len(batch) == 1:
            return [f"checker failed\t{batch[0].split(chr(9))[0]}"]
        middle = len(batch) // 2
        return run(command, batch[:middle]) + run(command, batch[middle:])

    with ThreadPoolExecutor(WORKERS) as pool:
        for command in checkers:
            results = pool.map(lambda batch, c=command: run(c, batch), batches(pending))
            found = dict(reversed(line.split("\t")) for lines in results for line in lines)
            statuses |= {
                file: s for file, s in found.items() if statuses.get(file, "same") == "same"
            }
    seen |= {digests[file] for file, status in statuses.items() if status == "same"}
    known.write_text("\n".join(sorted(seen)))
    return statuses


def options_from_command_line() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("language", choices=SUFFIXES)
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--tools", type=pathlib.Path, required=True)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "tools", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    return options


def main() -> None:
    options = options_from_command_line()
    language = options.language
    compare(options, ORACLES[language], SUFFIXES[language], fill_cache, meanings)


def compare(
    options: argparse.Namespace,
    name: str,
    suffixes: set[str],
    fill: Callable,
    find_meanings: Callable,
) -> None:
    options.work.mkdir(parents=True, exist_ok=True)
    build = ["cargo", "build", "--quiet", "-j2", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    paths = (path for path in options.corpus.rglob("*") if path.suffix in suffixes)
    files = sorted(str(path.relative_to(options.corpus)) for path in paths if path.is_file())
    files = [file for file in files if options.only in file]
    if options.sample and options.sample < len(files):
        files = random.Random(options.seed).sample(files, options.sample)

    sources = {file: (options.corpus / file).read_bytes() for file in files}
    comparable = {file: text for file, text in sources.items() if len(text) <= LARGEST}
    outputs = oracle(options, comparable, fill)
    report(options, name, sources, outputs, find_meanings)


def report(
    options: argparse.Namespace,
    name: str,
    sources: dict[str, bytes],
    outputs: dict[str, bytes | None],
    find_meanings: Callable,
) -> None:
    """Runs xfmt on the sources and reports how it differs from the oracle's outputs."""
    files = [*sources]
    ours = run_xfmt(options, files, "ours", "oracle")
    hug = run_xfmt(options, files, "hug", "hug")
    templates = {file for file, status in hug.items() if "template" in status}
    formattable = [f for f, text in outputs.items() if text is not None and f not in templates]
    expected_root = options.work / "expected"
    shutil.rmtree(expected_root, ignore_errors=True)
    expected_root.mkdir()
    identical, shipped, mismatched, total_lines = 0, 0, [], 0
    for file in formattable:
        expected = (outputs[file] or b"").replace(b"\r\n", b"\n")
        target = expected_root / file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(expected)
        total_lines += expected.count(b"\n")
        shipped += expected == (options.work / "hug" / file).read_bytes()
        if expected == (options.work / "ours" / file).read_bytes():
            identical += 1
        else:
            mismatched.append(file)
    for file in set(files) - set(formattable):
        (options.work / "ours" / file).unlink()

    found = find_meanings(options, files)
    refused = {file: hug[file] for file in formattable if hug[file].startswith("unformattable")}
    count = len(formattable)
    print(f"files: {len(files)}, of which {name} formats {count}")
    larger = sum(len(text) > LARGEST for text in sources.values())
    print(f"larger than {LARGEST} bytes, so not compared: {larger}")
    print(f"templates, left as they are: {len(templates)}")
    print(f"identical to {name}, apart from deliberate differences: {percent(identical, count)}")
    print(f"identical to {name} as shipped: {percent(shipped, count)}")
    differing = changed_lines(options.work, "ours", "expected")
    print(f"lines matching: {percent(total_lines - differing, total_lines)}")
    print(f"unformattable: {percent(len(refused), count)}")
    for meaning, times in sorted(Counter(found.values()).items()):
        print(f"{meaning}: {times}")
    for state in ("unstable", "crashed"):
        bad = [file for file in files if state in (hug[file], ours[file])]
        print(f"{state}: {len(bad)}")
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
