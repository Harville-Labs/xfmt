"""Compares xfmt's C and C++ formatting with clang-format's over a tree of files.

Usage: uv run --no-project --python 3.13 python -I scripts/oracle_c.py CORPUS WORK \
    --clang-format PATH [--sample N] [--seed N] [--show N] [--only TEXT]

WORK caches clang-format's output by file content between runs, and holds both of xfmt's outputs: `ours`
uses clang-format's layout throughout, `hug` is what xfmt ships.
"""

import argparse
import concurrent.futures
import hashlib
import pathlib
import random
import re
import shutil
import subprocess
import sys
from collections import Counter

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))

from oracle import changed_lines, percent, run_xfmt  # noqa: E402

STYLE = ROOT / "scripts/clang-format.yaml"
SUFFIXES = {".c", ".h", ".cc", ".cpp", ".cxx", ".hh", ".hpp", ".hxx", ".ipp"}
TOKEN = re.compile(rb"([a-z_]+) '(.*)'\t([^\t]*)\Z", re.DOTALL)
SPACE = re.compile(rb"\s+")
CONTINUED = re.compile(rb"\\[ \t]*\r?\n")
SECONDS = 3600
WORKERS = 4


def tokens(path: pathlib.Path) -> tuple[bytes, bytes, bytes]:
    """Digests the code with its directive boundaries, the comments, and the comments' places."""
    language = "c" if path.suffix == ".c" else "c++"
    command = ["clang", "-fsyntax-only", "-Xclang", "-dump-raw-tokens", "-x", language, path]
    dump = subprocess.run(command, capture_output=True, check=False).stderr
    code, comments, places = hashlib.sha256(), hashlib.sha256(), hashlib.sha256()
    count, directive_start = 0, 0
    in_directive = False
    previous = b""
    for record in re.split(rb"\]?\tLoc=<[^\n]*>\n", dump):
        match = TOKEN.match(record)
        if match is None:
            continue
        kind, text, flags = match.groups()
        if kind == b"comment":
            comments.update(SPACE.sub(b"", text) + b"\n")
            places.update(b"%d\n" % count)
            continue
        if kind == b"unknown" and not CONTINUED.sub(b"", text).strip():
            previous = b" "
            continue
        starts_line = b"StartOfLine" in flags
        if starts_line and (in_directive or kind == b"hash"):
            code.update(b"boundary\n")
            in_directive = kind == b"hash"
            directive_start = count
        takes_arguments = in_directive and count == directive_start + 3 and previous != b" "
        code.update(CONTINUED.sub(b"", text) + (b"touching\n" if takes_arguments else b"\n"))
        previous = text
        count += 1
    return code.digest(), comments.digest(), places.digest()


def compare(before: pathlib.Path, after: pathlib.Path) -> str:
    if before.read_bytes() == after.read_bytes():
        return "same"
    (code, comments, places), (new_code, new_comments, new_places) = tokens(before), tokens(after)
    if code != new_code:
        return "meaning changed"
    if comments != new_comments:
        return "comments lost"
    return "same" if places == new_places else "comments reordered"


def clang_format(source: pathlib.Path, target: pathlib.Path, cache: pathlib.Path, binary: str) -> str:
    key = hashlib.sha256(STYLE.read_bytes() + source.suffix.encode() + source.read_bytes())
    cached = cache / key.hexdigest()
    status = cached.with_suffix(".status")
    if not status.exists():
        command = [binary, f"--style=file:{STYLE}", source]
        try:
            with cached.open("wb") as out:
                run = subprocess.run(command, stdout=out, stderr=subprocess.PIPE, timeout=SECONDS)
            status.write_text("ok" if run.returncode == 0 else "failed")
        except subprocess.TimeoutExpired:
            status.write_text("timeout")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.unlink(missing_ok=True)
    target.hardlink_to(cached)
    return status.read_text()


def oracle_tree(corpus: pathlib.Path, work: pathlib.Path, files: list[str], binary: str) -> set[str]:
    cache = work / "cache"
    cache.mkdir(exist_ok=True)
    largest_first = sorted(files, key=lambda file: -(corpus / file).stat().st_size)
    with concurrent.futures.ThreadPoolExecutor(WORKERS) as pool:
        run = lambda file: clang_format(corpus / file, work / "clang-format" / file, cache, binary)
        statuses = zip(largest_first, pool.map(run, largest_first), strict=True)
        return {file for file, status in statuses if status != "ok"}


def sources(corpus: pathlib.Path) -> list[str]:
    paths = (path for path in corpus.rglob("*") if path.suffix in SUFFIXES and path.is_file())
    return sorted(str(path.relative_to(corpus)) for path in paths)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--clang-format", required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    parser.add_argument("--skip-meaning", action="store_true")
    arguments = parser.parse_args()
    corpus, work = arguments.corpus.resolve(), arguments.work.resolve()
    work.mkdir(parents=True, exist_ok=True)

    build = ["cargo", "build", "--quiet", "-j4", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    files = [file for file in sources(corpus) if arguments.only in file]
    if arguments.sample:
        files = random.Random(arguments.seed).sample(files, arguments.sample)
    failed = oracle_tree(corpus, work, files, arguments.clang_format)

    ours = run_xfmt(corpus, work / "ours", files, "ruff")
    hug = run_xfmt(corpus, work / "hug", files, "hug")
    expected_root = work / "expected"
    shutil.rmtree(expected_root, ignore_errors=True)
    identical, hugged, mismatched, total_lines = 0, 0, [], 0
    formattable = [file for file in files if file not in failed]
    for file in formattable:
        expected = (work / "clang-format" / file).read_bytes().replace(b"\r\n", b"\n")
        target = expected_root / file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(expected)
        total_lines += expected.count(b"\n")
        if expected == (work / "ours" / file).read_bytes():
            identical += 1
            hugged += expected != (work / "hug" / file).read_bytes()
        else:
            mismatched.append(file)
    for file in failed & set(files):
        (work / "ours" / file).unlink()

    meanings = dict.fromkeys(files, "not checked")
    if not arguments.skip_meaning:
        before, after = ([root / file for file in files] for root in (corpus, work / "hug"))
        with concurrent.futures.ProcessPoolExecutor(WORKERS) as pool:
            meanings = dict(zip(files, pool.map(compare, before, after), strict=True))
    meaning_counts = Counter(meanings.values())
    refused = {file: hug[file] for file in formattable if hug[file].startswith("unformattable")}
    count = len(formattable)
    print(f"files: {len(files)}, of which clang-format formats {count}")
    print(f"identical to clang-format, apart from deliberate layouts: {percent(identical, count)}")
    print(f"  of those, changed by the deliberate layouts: {hugged}")
    differing = changed_lines(work, "ours", "expected")
    print(f"lines matching: {percent(total_lines - differing, total_lines)}")
    print(f"unformattable: {percent(len(refused), count)}")
    for name in ("meaning changed", "comments lost", "comments reordered", "not checked"):
        print(f"{name}: {meaning_counts[name]}")
    for name in ("unstable", "crashed"):
        found = [file for file in files if name in (hug[file], ours[file])]
        print(f"{name}: {len(found)}")
        print("".join(f"  {file}\n" for file in found[: arguments.show]), end="")
    for file, meaning in meanings.items():
        if meaning not in ("same", "not checked"):
            print(f"  {meaning}: {file}")
    reasons = Counter(status.split(": ", 1)[1] for status in refused.values())
    for reason, times in reasons.most_common(arguments.show):
        example = next(file for file, status in refused.items() if status.endswith(reason))
        print(f"  {times} x {reason}: {example}:{refused[example].split(':')[1]}")
    (work / "mismatched").write_text("\n".join(mismatched))


if __name__ == "__main__":
    main()
