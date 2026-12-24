"""Compares xfmt's Python formatting with Ruff's over a tree of files.

Usage: uv run --no-project --python 3.13 python -I scripts/oracle.py CORPUS WORK \
    --ruff RUFF [--sample N] [--seed N] [--show N]

WORK holds Ruff's output, which is kept between runs, and both of xfmt's outputs: `ours` uses
Ruff's bracket layout, `hug` is what xfmt ships.
"""

import argparse
import ast
import io
import multiprocessing
import pathlib
import random
import re
import shutil
import subprocess
import sys
import tokenize
import warnings
from collections import Counter

ROOT = pathlib.Path(__file__).resolve().parent.parent
UNREADABLE = (SyntaxError, ValueError, RecursionError, MemoryError, tokenize.TokenError)


def normalize_docstrings(tree: ast.AST) -> ast.AST:
    for node in ast.walk(tree):
        if isinstance(node, ast.Constant):
            node.kind = None
        if not isinstance(node, ast.Module | ast.ClassDef | ast.FunctionDef | ast.AsyncFunctionDef):
            continue
        match node.body:
            case [ast.Expr(value=ast.Constant(value=str(text)) as constant), *_]:
                lines = text.strip().splitlines()
                constant.value = "\n".join(line.strip() for line in lines)
    return tree


def shape(source: bytes) -> str:
    return ast.dump(normalize_docstrings(ast.parse(source)))


def comments(source: bytes) -> list[str]:
    tokens = tokenize.tokenize(io.BytesIO(source).readline)
    texts = (token.string for token in tokens if token.type == tokenize.COMMENT)
    return ["".join(text[1:].split()) for text in texts]


def compare(paths: tuple[pathlib.Path, pathlib.Path]) -> str:
    warnings.simplefilter("ignore", category=SyntaxWarning)
    sys.setrecursionlimit(20_000)
    before, after = (path.read_bytes() for path in paths)
    if before == after:
        return "same"
    try:
        expected = shape(before)
        expected_comments = comments(before)
    except UNREADABLE:
        return "unparseable"
    try:
        if shape(after) != expected:
            return "meaning changed"
        actual_comments = comments(after)
    except UNREADABLE:
        return "meaning changed"
    if actual_comments == expected_comments:
        return "same"
    if sorted(actual_comments) == sorted(expected_comments):
        return "comments reordered"
    return "comments lost"


def ruff_tree(corpus: pathlib.Path, work: pathlib.Path, ruff: str) -> set[str]:
    tree, failures = work / "ruff", work / "ruff-failures"
    if not failures.exists():
        shutil.rmtree(tree, ignore_errors=True)
        for path in corpus.rglob("*.py"):
            target = tree / path.relative_to(corpus)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
        command = [ruff, "format", "--isolated", "--no-cache", "--line-length", "100", "."]
        result = subprocess.run(command, cwd=tree, capture_output=True, text=True, check=False)
        failed = [
            match[1]
            for line in result.stderr.splitlines()
            if (match := re.search(r"error: Failed to \w+ ([^:]+):", line))
        ]
        failures.write_text("\n".join(failed))
    return set(failures.read_text().split("\n"))


def run_xfmt(corpus: pathlib.Path, output: pathlib.Path, files: list[str], style: str) -> dict:
    shutil.rmtree(output, ignore_errors=True)
    binary = ROOT / "target/oracle/examples/format_tree"
    command = [binary, corpus, output, style]
    result = subprocess.run(command, input="\n".join(files), capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"format_tree failed: {result.stderr}")
    lines = (line.split("\t") for line in result.stdout.splitlines())
    return {file: status for status, file in lines}


def changed_lines(work: pathlib.Path, left: str, right: str) -> int:
    command = ["git", "diff", "--no-index", "--numstat", left, right]
    result = subprocess.run(command, cwd=work, capture_output=True, text=True, check=False)
    counts = (line.split("\t") for line in result.stdout.splitlines())
    return sum(int(count[1]) for count in counts if count[1] != "-")


def percent(part: int, whole: int) -> str:
    return f"{part} of {whole} ({100 * part / max(whole, 1):.2f}%)"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--ruff", required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    arguments = parser.parse_args()
    corpus, work = arguments.corpus.resolve(), arguments.work.resolve()
    work.mkdir(parents=True, exist_ok=True)

    build = ["cargo", "build", "--quiet", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    ruff_failed = ruff_tree(corpus, work, arguments.ruff)
    files = sorted(str(path.relative_to(corpus)) for path in corpus.rglob("*.py"))
    if arguments.sample:
        files = random.Random(arguments.seed).sample(files, arguments.sample)

    ours = run_xfmt(corpus, work / "ours", files, "ruff")
    hug = run_xfmt(corpus, work / "hug", files, "hug")
    expected_root = work / "expected"
    shutil.rmtree(expected_root, ignore_errors=True)
    identical, hugged, mismatched, line_endings, total_lines = 0, 0, [], 0, 0
    formattable = [file for file in files if file not in ruff_failed]
    for file in formattable:
        expected = (work / "ruff" / file).read_bytes()
        if b"\r\n" in expected:
            expected = expected.replace(b"\r\n", b"\n")
            line_endings += 1
        target = expected_root / file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(expected)
        total_lines += expected.count(b"\n")
        if expected == (work / "ours" / file).read_bytes():
            identical += 1
            hugged += expected != (work / "hug" / file).read_bytes()
        else:
            mismatched.append(file)
    for file in ruff_failed & set(files):
        (work / "ours" / file).unlink()

    with multiprocessing.Pool() as pool:
        pairs = [(corpus / file, work / "hug" / file) for file in files]
        meanings = dict(zip(files, pool.map(compare, pairs, chunksize=8), strict=True))
    meaning_counts = Counter(meanings.values())
    refused = {file: hug[file] for file in formattable if hug[file].startswith("unformattable")}
    count = len(formattable)
    print(f"files: {len(files)}, of which Ruff formats {count}")
    print(f"identical to Ruff, apart from hugging: {percent(identical, count)}")
    print(f"  of those, changed by hugging: {hugged}; compared as LF, not CRLF: {line_endings}")
    differing = changed_lines(work, "ours", "expected")
    print(f"lines matching: {percent(total_lines - differing, total_lines)}")
    print(f"unformattable: {percent(len(refused), count)}")
    for name in ("meaning changed", "comments lost", "comments reordered", "unparseable"):
        print(f"{name}: {meaning_counts[name]}")
    for name in ("unstable", "crashed"):
        found = [file for file in files if name in (hug[file], ours[file])]
        print(f"{name}: {len(found)}")
        print("".join(f"  {file}\n" for file in found[: arguments.show]), end="")
    for file, meaning in meanings.items():
        if meaning not in ("same", "unparseable"):
            print(f"  {meaning}: {file}")
    reasons = Counter(status.split(": ", 1)[1] for status in refused.values())
    for reason, times in reasons.most_common(arguments.show):
        example = next(file for file, status in refused.items() if status.endswith(reason))
        print(f"  {times} x {reason}: {example}:{refused[example].split(':')[1]}")
    (work / "mismatched").write_text("\n".join(mismatched))


if __name__ == "__main__":
    main()
