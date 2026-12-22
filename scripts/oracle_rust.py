"""Compares xfmt's Rust formatting with rustfmt's over a tree of files.

Usage: uv run --no-project --python 3.13 python -I scripts/oracle_rust.py CORPUS WORK \
    [--sample N] [--seed N] [--show N] [--kept]

WORK holds rustfmt's output for every input it has seen, and xfmt's output in `ours`. `--kept`
compares the input itself instead of xfmt's output, which gives the baseline.
"""

import argparse
import hashlib
import multiprocessing
import pathlib
import random
import shutil
import subprocess
import sys
from collections import Counter

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from oracle import changed_lines, percent, run_xfmt  # noqa: E402

EDITIONS = ("2024", "2021", "2018", "2015")
TIMEOUT_SECONDS = 60
WORKERS = 4


def ask_rustfmt(paths: tuple[pathlib.Path, pathlib.Path]) -> tuple[str, str]:
    """Returns the edition that worked, or why none did, and the digest of the input.

    The answer for each input is kept in the cache under that digest.
    """
    source, cache = paths
    text = source.read_bytes()
    digest = hashlib.sha256(text).hexdigest()
    folder = cache / digest[:2]
    known = folder / f"{digest}.edition"
    if known.exists():
        return known.read_text(), digest
    folder.mkdir(parents=True, exist_ok=True)
    answer = "failed"
    for edition in EDITIONS:
        command = ["rustfmt", "--edition", edition, "--config", "max_width=100"]
        try:
            result = subprocess.run(
                command, input=text, capture_output=True, cwd="/", timeout=TIMEOUT_SECONDS
            )
        except subprocess.TimeoutExpired:
            answer = "timeout"
            break
        if result.stdout or not text.strip():
            (folder / digest).write_bytes(result.stdout)
            answer = edition
            break
    known.write_text(answer)
    return answer, digest


def ask_about_all(corpus: pathlib.Path, cache: pathlib.Path, files: list[str]) -> dict:
    with multiprocessing.Pool(WORKERS) as pool:
        pairs = [(corpus / file, cache) for file in files]
        return dict(zip(files, pool.imap(ask_rustfmt, pairs, chunksize=16), strict=True))


def check_meaning(corpus: pathlib.Path, output: pathlib.Path, files: list[str]) -> dict[str, str]:
    checker = ROOT / "scripts/rust_meaning"
    build = ["cargo", "build", "--quiet", "--release", "--locked", "-j4"]
    subprocess.run(build, cwd=checker, check=True)
    binary = checker / "target/release/rust_meaning"
    command = [binary, corpus, output]
    result = subprocess.run(command, input="\n".join(files), capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"rust_meaning failed: {result.stderr}")
    lines = (line.split("\t") for line in result.stdout.splitlines())
    return {file: status for status, file in lines}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--kept", action="store_true")
    arguments = parser.parse_args()
    corpus, work = arguments.corpus.resolve(), arguments.work.resolve()
    work.mkdir(parents=True, exist_ok=True)

    cache = work / "oracle-cache"
    found = (path for path in corpus.rglob("*.rs") if path.is_file())
    files = sorted(str(path.relative_to(corpus)) for path in found)
    if arguments.sample:
        files = random.Random(arguments.seed).sample(files, arguments.sample)
    answers = ask_about_all(corpus, cache, files)
    formattable = [file for file in files if answers[file][0].isdigit()]

    if arguments.kept:
        output, statuses = corpus, dict.fromkeys(files, "ok")
    else:
        build = ["cargo", "build", "--quiet", "-j4", "--profile", "oracle"]
        subprocess.run([*build, "--example", "format_tree", "-p", "xfmt_format"], cwd=ROOT, check=True)
        output = work / "ours"
        statuses = run_xfmt(corpus, output, files, "ruff")
    expected_root, actual_root = work / "expected", work / "actual"
    for root in (expected_root, actual_root):
        shutil.rmtree(root, ignore_errors=True)
    identical, mismatched, total_lines = 0, [], 0
    for file in formattable:
        expected = (cache / answers[file][1][:2] / answers[file][1]).read_bytes().replace(b"\r\n", b"\n")
        actual = (output / file).read_bytes()
        total_lines += expected.count(b"\n")
        if expected == actual:
            identical += 1
            continue
        mismatched.append(file)
        for root, text in ((expected_root, expected), (actual_root, actual)):
            target = root / file
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(text)

    count = len(formattable)
    chosen = Counter(answers[file][0] for file in files)
    print(f"files: {len(files)}, of which rustfmt formats {count}: {dict(chosen)}")
    print(f"identical to rustfmt: {percent(identical, count)}")
    differing = changed_lines(work, "actual", "expected") if mismatched else 0
    print(f"lines matching: {percent(total_lines - differing, total_lines)}")
    if not arguments.kept:
        meanings = check_meaning(corpus, output, files)
        report(statuses, meanings, formattable, arguments.show)
    (work / "mismatched").write_text("\n".join(mismatched))


def report(
    statuses: dict[str, str], meanings: dict[str, str], formattable: list[str], show: int
) -> None:
    refused = [file for file in formattable if statuses[file].startswith("unformattable")]
    print(f"unformattable: {percent(len(refused), len(formattable))}")
    for meaning, times in Counter(meanings.values()).most_common():
        print(f"{meaning}: {times}")
        if meaning != "same":
            found = [file for file in meanings if meanings[file] == meaning]
            print("".join(f"  {file}\n" for file in found[:show]), end="")
    for name in ("unstable", "crashed", "unsupported language"):
        found = [file for file, status in statuses.items() if status == name]
        print(f"{name}: {len(found)}")
        print("".join(f"  {file}\n" for file in found[:show]), end="")
    reasons = Counter(statuses[file].split(": ", 1)[1] for file in refused)
    for reason, times in reasons.most_common(show):
        example = next(file for file in refused if statuses[file].endswith(reason))
        print(f"  {times} x {reason}: {example}:{statuses[example].split(':')[1]}")


if __name__ == "__main__":
    main()
