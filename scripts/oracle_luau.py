"""Compares xfmt's Luau formatting with StyLua's over a tree of files.

Usage: uv run --no-project --python 3.13 python scripts/oracle_luau.py CORPUS WORK \
    --guard GUARD [--sample N] [--seed N] [--show N] [--only TEXT]

GUARD runs a command under a memory limit. WORK keeps StyLua's output by file content, and xfmt's.
Luau's own parser, `luau-ast`, checks that every changed file has the same syntax and comments.
"""

import argparse
import hashlib
import json
import pathlib
import shutil
from concurrent.futures import ThreadPoolExecutor

from oracle_config import compare
from oracle_typescript import FAILED, WORKERS, guarded

STYLUA = [
    "--column-width=100",
    "--indent-type=Spaces",
    "--indent-width=4",
    "--syntax=All",
    "--no-editorconfig",
    "--allow-hidden",
]


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    """Formats sources the cache lacks, one at a time, as StyLua doesn't name those it can't read."""
    folder = options.work / "scratch" / files[0].name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    for file in files:
        target = folder / f"source{file.suffix}"
        target.write_bytes(file.read_bytes())
        result = guarded(options, ["stylua", *STYLUA, target.name], cwd=folder)
        output = target.read_bytes() if result.returncode == 0 else FAILED
        (options.work / "oracle" / file.name).write_bytes(output)
    shutil.rmtree(folder)


def plain(node: object, *, drops_parentheses: bool = False) -> object:
    """A syntax tree without places, and without the parentheses that never matter."""
    if isinstance(node, list):
        return [plain(item) for item in node]
    if not isinstance(node, dict):
        return node
    if node.get("type") == "AstExprGroup" and (
        drops_parentheses or node["expr"].get("type") == "AstExprGroup"
    ):
        return plain(node["expr"], drops_parentheses=drops_parentheses)
    return {
        name: plain(value, drops_parentheses=name == "condition")
        for name, value in node.items()
        if not name.lower().endswith("location") and name != "commentLocations"
    }


def read(options: argparse.Namespace, path: pathlib.Path) -> tuple[str, list[bytes]] | None:
    result = guarded(options, ["luau-ast", path], errors="surrogateescape")
    if result.returncode != 0:
        return None
    tree = json.loads(result.stdout, parse_float=str, strict=False)
    lines = path.read_bytes().splitlines(keepends=True)
    starts = [0]
    for line in lines:
        starts.append(starts[-1] + len(line))
    source = b"".join(lines)
    comments = []
    for comment in tree["commentLocations"]:
        start, end = (
            starts[int(line)] + int(column)
            for line, column in (place.split(",") for place in comment["location"].split(" - "))
        )
        comments.append(source[start:end].replace(b"\r\n", b"\n").rstrip())
    return json.dumps(plain(tree["root"])), comments


def meaning(options: argparse.Namespace, file: str) -> str:
    before, after = options.corpus / file, options.work / "hug" / file
    old = read(options, before)
    if old is None:
        return "unparseable"
    new = read(options, after)
    if new is None:
        return "no longer parses"
    if old[0] != new[0]:
        return "different syntax"
    return "same" if old[1] == new[1] else "different comments"


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Checks every changed file, remembering the pairs that were found to be the same."""
    known = options.work / "meanings"
    seen = set(known.read_text().split("\n")) if known.exists() else set()
    statuses, digests = {}, {}
    for file in files:
        old, new = ((root / file).read_bytes() for root in (options.corpus, options.work / "hug"))
        digests[file] = hashlib.sha256(old + b"\0" + new).hexdigest()
        if old == new or digests[file] in seen:
            statuses[file] = "same"
    pending = [file for file in files if file not in statuses]
    with ThreadPoolExecutor(WORKERS) as pool:
        found = pool.map(lambda file: meaning(options, file), pending)
        statuses |= dict(zip(pending, found, strict=True))
    seen |= {digests[file] for file, status in statuses.items() if status == "same"}
    known.write_text("\n".join(sorted(seen)))
    return statuses


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    compare(options, "StyLua", {".lua", ".luau"}, fill_cache, meanings)


if __name__ == "__main__":
    main()
