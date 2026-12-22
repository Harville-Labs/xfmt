"""Compares xfmt's C and C++ formatting with clang-format's over a tree of files.

Usage: uv run --no-project --python 3.13 python scripts/oracle_c.py CORPUS WORK \
    --clang-format PATH --guard GUARD [--sample N] [--seed N] [--show N] [--only TEXT]

GUARD runs a command under a memory limit. WORK keeps clang-format's output by file content, so
it never formats the same source twice, and both of xfmt's outputs: `ours` uses clang-format's
layout, `hug` is what xfmt ships. Files over 1 MB are checked for meaning and stability only.
"""

import argparse
import hashlib
import pathlib
import random
import re
import shutil
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

from oracle import ROOT, changed_lines, percent
from oracle_typescript import FAILED, LARGEST, WORKERS, guarded, run_xfmt

STYLE = ROOT / "scripts/clang-format.yaml"
SUFFIXES = {".c", ".h", ".cc", ".cpp", ".cxx", ".hh", ".hpp", ".hxx", ".ipp"}
BATCH_BYTES = 1_500_000
RECORD = re.compile(rb"\]?\tLoc=<([^\n]*?):\d+:\d+[^\n]*>\n")
TOKEN = re.compile(rb"([a-z_]+) '(.*?)'\t((?: \[.*)?)\Z", re.DOTALL)
SPACE = re.compile(rb"\s+")
CONTINUED = re.compile(rb"\\[ \t]*\r?\n")


def batches(files: list[pathlib.Path]) -> list[list[pathlib.Path]]:
    groups, room = [], 0
    for file in files:
        size = file.stat().st_size
        if size > room or not groups or len(groups[-1]) == 60:
            groups.append([])
            room = BATCH_BYTES
        groups[-1].append(file)
        room -= size
    return groups


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    """Formats sources the cache lacks, one file at a time in one process."""
    with tempfile.TemporaryDirectory(dir=options.work) as folder:
        copies = [pathlib.Path(shutil.copy(file, folder)) for file in files]
        command = [options.clang_format, f"--style=file:{STYLE}", "-i", *copies]
        result = guarded(options, command)
        if result.returncode == 0:
            for copy in copies:
                shutil.move(copy, options.work / "oracle" / copy.name)
            return
    if len(files) == 1:
        (options.work / "oracle" / files[0].name).write_bytes(FAILED)
        print(f"clang-format failed with {result.returncode}: {files[0].name}", flush=True)
        return
    middle = len(files) // 2
    fill_cache(options, files[:middle])
    fill_cache(options, files[middle:])


def clang_format(options: argparse.Namespace, files: list[str]) -> dict[str, bytes | None]:
    """Returns clang-format's output for each file, or `None` where it failed."""
    cache, pending = options.work / "oracle", options.work / "pending"
    cache.mkdir(exist_ok=True)
    shutil.rmtree(pending, ignore_errors=True)
    pending.mkdir()
    names, missing = {}, {}
    for file in files:
        source = options.corpus / file
        digest = hashlib.sha256(STYLE.read_bytes() + source.read_bytes()).hexdigest()
        names[file] = digest + source.suffix
        if not (cache / names[file]).exists() and names[file] not in missing:
            missing[names[file]] = pathlib.Path(shutil.copy(source, pending / names[file]))
    with ThreadPoolExecutor(WORKERS) as pool:
        list(pool.map(lambda batch: fill_cache(options, batch), batches([*missing.values()])))
    outputs = {file: (cache / name).read_bytes() for file, name in names.items()}
    return {file: None if text == FAILED else text for file, text in outputs.items()}


class Digest:
    """The code with its directive boundaries, the comments, and where the comments stand."""

    def __init__(self) -> None:
        self.code, self.comments, self.places = (hashlib.sha256() for _ in range(3))
        self.count = self.directive_start = 0
        self.in_directive = self.in_macro = self.starts_line = False
        self.previous = b""

    def add(self, kind: bytes, text: bytes, flags: bytes) -> None:
        starts_line = self.starts_line or b"StartOfLine" in flags
        is_blank = kind == b"unknown" and not CONTINUED.sub(b"", text).strip()
        self.starts_line = starts_line and is_blank
        if starts_line and not self.starts_line and (self.in_directive or kind == b"hash"):
            self.code.update(b"boundary\n")
            self.in_directive = kind == b"hash"
            self.directive_start = self.count
        if kind == b"comment":
            self.comments.update(SPACE.sub(b"", CONTINUED.sub(b"", text)) + b"\n")
            self.places.update(b"%d\n" % self.count)
            return
        text = CONTINUED.sub(b"", text)
        if is_blank:
            self.previous = b" "
            return
        if self.count == self.directive_start + 1:
            self.in_macro = self.in_directive and text == b"define"
        follows_name = self.in_macro and self.count == self.directive_start + 3
        touches = follows_name and self.previous != b" "
        self.code.update(text + (b"\ntouching\n" if touches else b"\n"))
        self.previous = text
        self.count += 1

    def values(self) -> tuple[bytes, bytes, bytes]:
        return self.code.digest(), self.comments.digest(), self.places.digest()


def digests(options: argparse.Namespace, files: list[pathlib.Path]) -> dict[str, tuple]:
    """Reads files with clang's raw lexer, which shares nothing with xfmt's own check."""
    command = ["clang", "-fsyntax-only", "-Xclang", "-dump-raw-tokens", "-x"]
    language = "c" if files[0].suffix == ".c" else "c++"
    result = guarded(options, [*command, language, *files], text=False)
    if result.returncode in (124, 137):
        if len(files) == 1:
            return {}
        middle = len(files) // 2
        return digests(options, files[:middle]) | digests(options, files[middle:])
    found = {str(file): Digest() for file in files}
    parts = RECORD.split(result.stderr)
    for record, location in zip(parts[::2], parts[1::2], strict=False):
        match = TOKEN.search(record)
        digest = found.get(location.decode())
        if not match:
            raise ValueError(
                f"clang wrote a token in a form this script can't read: {record[-200:]!r}"
            )
        if digest:
            digest.add(*match.groups())
    return {file: digest.values() for file, digest in found.items()}


def judge(before: tuple | None, after: tuple | None) -> str:
    if before is None or after is None:
        return "checker failed"
    if before[0] != after[0]:
        return "meaning changed"
    if before[1] != after[1]:
        return "comments lost"
    return "same" if before[2] == after[2] else "comments reordered"


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Checks every changed file, remembering the pairs that were found to be the same."""
    known = options.work / "meanings"
    seen = set(known.read_text().split("\n")) if known.exists() else set()
    checker = pathlib.Path(__file__).read_bytes()
    statuses, keys, pending, paths = {}, {}, {}, {"c": [], "c++": []}
    for file in files:
        before, after = options.corpus / file, options.work / "hug" / file
        old, new = before.read_bytes(), after.read_bytes()
        keys[file] = hashlib.sha256(checker + old + b"\0" + new).hexdigest()
        if old == new or keys[file] in seen:
            statuses[file] = "same"
        elif keys[file] not in pending:
            pending[keys[file]] = file
            paths["c" if before.suffix == ".c" else "c++"] += [before, after]
    results = {}
    with ThreadPoolExecutor(WORKERS) as pool:
        groups = [group for group in map(batches, paths.values()) for group in group]
        for found in pool.map(lambda group: digests(options, group), groups):
            results |= found
    judged = {}
    for name, file in pending.items():
        pair = (results.get(str(root / file)) for root in (options.corpus, options.work / "hug"))
        judged[name] = judge(*pair)
    for file in files:
        statuses.setdefault(file, judged.get(keys[file], "same"))
    with known.open("a") as out:
        out.writelines(f"{keys[file]}\n" for file in files if statuses[file] == "same")
    return statuses


def options_from_command_line() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--clang-format", type=pathlib.Path, required=True)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "clang_format", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    options.work.mkdir(parents=True, exist_ok=True)
    return options


def main() -> None:
    options = options_from_command_line()
    paths = (path for path in options.corpus.rglob("*") if path.suffix in SUFFIXES)
    files = sorted(str(path.relative_to(options.corpus)) for path in paths if path.is_file())
    files = [file for file in files if options.only in file]
    if options.sample and options.sample < len(files):
        files = random.Random(options.seed).sample(files, options.sample)
    large = {file for file in files if (options.corpus / file).stat().st_size > LARGEST}

    expected = clang_format(options, [file for file in files if file not in large])
    ours = run_xfmt(options, files, "ours", "oracle")
    hug = run_xfmt(options, files, "hug", "hug")
    shutil.rmtree(options.work / "expected", ignore_errors=True)
    formattable = [file for file, text in expected.items() if text is not None]
    identical, hugged, mismatched, total_lines = 0, 0, [], 0
    for file in formattable:
        text = expected[file].replace(b"\r\n", b"\n")
        target = options.work / "expected" / file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(text)
        total_lines += text.count(b"\n")
        if text == (options.work / "ours" / file).read_bytes():
            identical += 1
            hugged += text != (options.work / "hug" / file).read_bytes()
        else:
            mismatched.append(file)
    for file in set(files) - set(formattable):
        (options.work / "ours" / file).unlink(missing_ok=True)

    judged = meanings(options, files)
    refused = {file: hug[file] for file in files if hug[file].startswith("unformattable")}
    count = len(formattable)
    print(f"files: {len(files)}, of which clang-format formats {count}")
    print(f"  over 1 MB, so not compared: {len(large)}")
    print(f"identical to clang-format, apart from hugging: {percent(identical, count)}")
    print(f"  of those, changed by hugging: {hugged}")
    differing = changed_lines(options.work, "ours", "expected")
    print(f"lines matching: {percent(total_lines - differing, total_lines)}")
    print(f"unformattable: {percent(len(refused), len(files))}")
    problems = ("meaning changed", "comments lost", "comments reordered", "checker failed")
    for name in problems:
        found = [file for file in files if judged[file] == name]
        print(f"{name}: {len(found)}")
        print("".join(f"  {file}\n" for file in found[: options.show]), end="")
    for name in ("unstable", "crashed"):
        found = [file for file in files if name in (hug[file], ours[file])]
        print(f"{name}: {len(found)}")
        print("".join(f"  {file}\n" for file in found[: options.show]), end="")
    reasons = Counter(status.split(": ", 1)[1] for status in refused.values())
    for reason, times in reasons.most_common(options.show):
        example = next(file for file, status in refused.items() if status.endswith(reason))
        print(f"  {times} x {reason}: {example}:{refused[example].split(':')[1]}")
    (options.work / "mismatched").write_text("\n".join(mismatched))


if __name__ == "__main__":
    main()
