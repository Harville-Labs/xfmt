"""Checks that pairs of scripts run the same commands and have the same comments.

Usage: python3 -I scripts/meaning_shell.py TOOLS < PAIRS

Each line of PAIRS holds a name and two paths, with tabs between them. TOOLS holds `shfmt`, whose
syntax trees are compared without their positions, and every Bash whose `-n` has to agree. `-n`
reads a script without running it.
"""

import json
import pathlib
import subprocess
import sys

POSITION = {"Offset", "Line", "Col"}
STYLE = {"Backquotes"}


def tree(tools: pathlib.Path, source: bytes) -> dict | None:
    for dialect in ("auto", "bash"):
        name = ["-filename", "a.sh"] if dialect == "auto" else ["-ln", dialect]
        command = [tools / "shfmt", *name, "--to-json"]
        result = subprocess.run(command, input=source, capture_output=True, check=False)
        if result.returncode == 0:
            return json.loads(result.stdout)
    return None


def strip(node, comments: list):
    """Removes positions, and moves comments to a list of their own."""
    if isinstance(node, list):
        return [strip(child, comments) for child in node if not is_comment(child, comments)]
    if not isinstance(node, dict):
        return node
    kept = {}
    for name, child in node.items():
        if name in STYLE:
            continue
        if isinstance(child, dict) and set(child) <= POSITION:
            continue
        stripped = strip(child, comments)
        if stripped != []:
            kept[name] = stripped
    return kept


def is_comment(node, comments: list) -> bool:
    if not (isinstance(node, dict) and "Hash" in node):
        return False
    comments.append((node["Hash"].get("Offset", 0), node.get("Text", "").rstrip()))
    return True


def compare(tools: pathlib.Path, before: bytes, after: bytes) -> str:
    trees = [tree(tools, before), tree(tools, after)]
    if trees[0] is None:
        return "unparseable"
    if trees[1] is None:
        return "meaning changed"
    comments: list[list] = [[], []]
    stripped = [strip(node, found) for node, found in zip(trees, comments, strict=True)]
    if stripped[0] != stripped[1]:
        return "meaning changed"
    texts = [[text for _, text in sorted(found)] for found in comments]
    if texts[0] != texts[1]:
        return "comments lost" if sorted(texts[0]) != sorted(texts[1]) else "comments reordered"
    is_for_bash = b"bash" in before.split(b"\n", 1)[0]
    for bash in sorted(tools.glob("bash*")):
        if is_for_bash and bash.name == "bash-dash":
            continue
        checks = [
            subprocess.run([bash, "-n"], input=source, capture_output=True, check=False).returncode
            for source in (before, after)
        ]
        if checks[0] != checks[1]:
            return f"{bash.name} disagrees"
    return "same"


def main() -> None:
    sys.setrecursionlimit(20_000)
    tools = pathlib.Path(sys.argv[1])
    for line in sys.stdin.read().splitlines():
        name, before, after = line.split("\t")
        sources = (pathlib.Path(path).read_bytes() for path in (before, after))
        print(f"{compare(tools, *sources)}\t{name}")


if __name__ == "__main__":
    main()
