"""Compares xfmt's shell formatting with shfmt's over a tree of files.

Usage: uv run --no-project --python 3.13 python scripts/oracle_shell.py CORPUS WORK \
    --tools TOOLS --guard GUARD [--sample N] [--seed N] [--show N] [--only TEXT]

TOOLS holds `shfmt` and every Bash to check the syntax with, each named `bash*`. GUARD runs a
command under a memory limit. No script from CORPUS ever runs. WORK keeps shfmt's output by file
content, and both of xfmt's outputs: `ours` has shfmt's layout, `hug` is what xfmt ships.
"""

import argparse
import difflib
import hashlib
import pathlib
import re
import shutil
from concurrent.futures import ThreadPoolExecutor

from oracle_config import compare
from oracle_typescript import FAILED, WORKERS, batches, guarded


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    """Formats sources the cache lacks. Scripts for `sh` that use Bash syntax are read as Bash."""
    folder = options.work / "scratch" / files[0].name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    names = [f"{index}.sh" for index in range(len(files))]
    for name, file in zip(names, files, strict=True):
        (folder / name).write_bytes(file.read_bytes())
    failed = names
    for dialect in ("auto", "bash"):
        command = [options.tools / "shfmt", "-i", "2", "-ln", dialect, "-w", *failed]
        result = guarded(options, command, cwd=folder)
        if result.returncode in (124, 137):
            if len(files) == 1:
                (options.work / "oracle" / files[0].name).write_bytes(FAILED)
                return
            middle = len(files) // 2
            fill_cache(options, files[:middle])
            fill_cache(options, files[middle:])
            return
        failed = sorted(set(re.findall(r"^(\d+\.sh):\d+:\d+: ", result.stderr, re.MULTILINE)))
        if not failed:
            break
    for name, file in zip(names, files, strict=True):
        output = FAILED if name in failed else (folder / name).read_bytes()
        (options.work / "oracle" / file.name).write_bytes(output)
    shutil.rmtree(folder)


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Checks every changed file, remembering the pairs that were found to be the same."""
    known = options.work / "meanings"
    seen = set(known.read_text().split("\n")) if known.exists() else set()
    checker = pathlib.Path(__file__).parent / "meaning_shell.py"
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
        command = ["python3", "-I", checker, options.tools]
        result = guarded(options, command, input="\n".join(batch))
        if result.returncode == 0:
            return result.stdout.splitlines()
        if len(batch) == 1:
            return [f"checker failed\t{batch[0].split(chr(9))[0]}"]
        middle = len(batch) // 2
        return run(batch[:middle]) + run(batch[middle:])

    with ThreadPoolExecutor(WORKERS) as pool:
        for lines in pool.map(run, batches(pending)):
            statuses |= dict(reversed(line.split("\t")) for line in lines)
    seen |= {digests[file] for file, status in statuses.items() if status == "same"}
    known.write_text("\n".join(sorted(seen)))
    return statuses


def keeps_backquotes(work: pathlib.Path, file: str) -> bool:
    """Whether each run of lines that differs from shfmt's still has a backquote in xfmt's."""
    expected, ours = (
        (work / side / file).read_bytes().split(b"\n") for side in ("expected", "ours")
    )
    changes = difflib.SequenceMatcher(None, expected, ours, autojunk=False).get_opcodes()
    return all(
        any(b"`" in line for line in ours[start:end])
        for kind, _, _, start, end in changes
        if kind != "equal"
    )


def main() -> None:
    parser = argparse.ArgumentParser()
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
    compare(options, "shfmt", {".sh", ".bash"}, fill_cache, meanings)
    mismatched = (options.work / "mismatched").read_text().split()
    count = sum(keeps_backquotes(options.work, file) for file in mismatched)
    print(f"more files that differ only where xfmt keeps backquotes: {count}")


if __name__ == "__main__":
    main()
