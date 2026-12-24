"""Compares xfmt's Rust formatting with rustfmt's over a tree of files.

Usage: uv run --no-project --python 3.13 python -I scripts/oracle_rust.py CORPUS WORK \
    [--sample N] [--seed N] [--show N] [--kept]

WORK holds rustfmt's output for every input it has seen, and xfmt's output in `ours`. `--kept`
compares the input itself instead of xfmt's output, which gives the baseline. Files over 1 MB are
not compared with rustfmt, but every other check covers them.
"""

import argparse
import hashlib
import pathlib
import random
import shutil
import subprocess
import sys
from collections import Counter

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from guarded import run_guarded
from oracle import changed_lines, percent

EDITIONS = ("2024", "2021", "2018", "2015")
MOST_BYTES = 1_000_000
RUSTFMT_BATCH = 200
BATCH = 2500


def places(cache: pathlib.Path, digest: str) -> tuple[pathlib.Path, pathlib.Path]:
    folder = cache / digest[:2]
    return folder / digest, folder / f"{digest}.edition"


def ask_rustfmt(corpus: pathlib.Path, cache: pathlib.Path) -> None:
    """Formats each file named on standard input and keeps the answer under its digest."""
    for name in sys.stdin.read().splitlines():
        text = (corpus / name).read_bytes()
        output, edition_file = places(cache, hashlib.sha256(text).hexdigest())
        output.parent.mkdir(parents=True, exist_ok=True)
        answer = "failed"
        for edition in EDITIONS:
            command = [
                "rustfmt",
                "--edition",
                edition,
                "--style-edition",
                "2024",
                "--config",
                "max_width=100",
            ]
            result = subprocess.run(command, input=text, capture_output=True, cwd="/", check=False)
            if result.stdout or not text.strip():
                output.write_bytes(result.stdout)
                answer = edition
                break
        edition_file.write_text(answer)
        print(f"{answer}\t{name}")


def ask_about_all(corpus: pathlib.Path, cache: pathlib.Path, files: list[str]) -> dict:
    digests = {file: hashlib.sha256((corpus / file).read_bytes()).hexdigest() for file in files}
    unknown = {digest: file for file, digest in digests.items()}
    unknown = {file: digest for digest, file in unknown.items()}
    unknown = {file: name for file, name in unknown.items() if not places(cache, name)[1].exists()}
    command = [sys.executable, "-I", __file__, str(corpus), str(cache), "--ask"]
    for file, answer in run_guarded(command, sorted(unknown), RUSTFMT_BATCH).items():
        places(cache, unknown[file])[1].write_text(answer)
    return {file: (places(cache, name)[1].read_text(), name) for file, name in digests.items()}


def format_all(corpus: pathlib.Path, output: pathlib.Path, files: list[str]) -> dict[str, str]:
    build = ["cargo", "build", "--quiet", "-j2", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    shutil.rmtree(output, ignore_errors=True)
    command = [ROOT / "target/oracle/examples/format_tree", corpus, output, "oracle", "1"]
    return run_guarded(command, files, BATCH)


def check_meaning(corpus: pathlib.Path, output: pathlib.Path, files: list[str]) -> dict[str, str]:
    checker = ROOT / "scripts/rust_meaning"
    build = ["cargo", "build", "--quiet", "--release", "--locked", "-j2"]
    subprocess.run(build, cwd=checker, check=True)
    command = [checker / "target/release/rust_meaning", corpus, output]
    return run_guarded(command, files, BATCH)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--kept", action="store_true")
    parser.add_argument("--ask", action="store_true", help=argparse.SUPPRESS)
    arguments = parser.parse_args()
    corpus, work = arguments.corpus.resolve(), arguments.work.resolve()
    if arguments.ask:
        ask_rustfmt(corpus, work)
        return
    work.mkdir(parents=True, exist_ok=True)

    cache = work / "oracle-cache"
    found = (path for path in corpus.rglob("*.rs") if path.is_file())
    files = sorted(str(path.relative_to(corpus)) for path in found)
    if arguments.sample:
        files = random.Random(arguments.seed).sample(files, arguments.sample)
    small = [file for file in files if (corpus / file).stat().st_size <= MOST_BYTES]
    answers = ask_about_all(corpus, cache, small)
    formattable = [file for file in small if answers[file][0].isdigit()]

    output, statuses = corpus, dict.fromkeys(files, "ok")
    if not arguments.kept:
        output = work / "ours"
        statuses = format_all(corpus, output, files)
    expected_root, actual_root = work / "expected", work / "actual"
    for root in (expected_root, actual_root):
        shutil.rmtree(root, ignore_errors=True)
    identical, mismatched, total_lines = 0, [], 0
    for file in formattable:
        oracle = places(cache, answers[file][1])[0]
        expected = oracle.read_bytes().replace(b"\r\n", b"\n")
        actual = (output / file).read_bytes() if (output / file).exists() else b""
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
    chosen = Counter(answers[file][0] for file in small)
    print(f"files: {len(files)}, over 1 MB: {len(files) - len(small)}")
    print(f"of the others, rustfmt formats {count}, by edition: {dict(chosen)}")
    print(f"identical to rustfmt: {percent(identical, count)}")
    differing = changed_lines(work, "actual", "expected") if mismatched else 0
    print(f"lines matching: {percent(total_lines - differing, total_lines)}")
    if not arguments.kept:
        report(statuses, check_meaning(corpus, output, files), formattable, arguments.show)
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
    others = sorted({name for name in statuses.values() if not name.startswith("unformattable")})
    for name in others:
        found = [file for file, status in statuses.items() if status == name]
        print(f"{name}: {len(found)}")
        if name != "ok":
            print("".join(f"  {file}\n" for file in found[:show]), end="")
    reasons = Counter(statuses[file].split(": ", 1)[1] for file in refused)
    for reason, times in reasons.most_common(show):
        example = next(file for file in refused if statuses[file].endswith(reason))
        print(f"  {times} x {reason}: {example}:{statuses[example].split(':')[1]}")


if __name__ == "__main__":
    main()
