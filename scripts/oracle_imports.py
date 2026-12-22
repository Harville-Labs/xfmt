"""Compare how xfmt and Ruff delete and sort Python imports.

Usage: oracle_imports.py CORPUS --ruff PATH --xfmt PATH --work FOLDER [--show N]

Both fix their own copy of the corpus. `ruff format` then formats both copies, so that only the
imports and the comments between them are compared.
"""

import argparse
import ast
import difflib
from pathlib import Path

from fixes_corpus import copy_projects, each_file, guarded

SUFFIXES = (".py", ".pyi")
FIX = ["check", "--isolated", "--no-cache", "--quiet", "--select", "F401,I", "--fix", "."]
FORMAT = ["format", "--isolated", "--no-cache", "--quiet", "."]
IMPORTS = (ast.Import, ast.ImportFrom)


def import_blocks(source: str) -> list[str]:
    """The text of each run of imports, with the comments above and between them."""
    lines = source.splitlines()
    blocks = []
    for node in ast.walk(ast.parse(source)):
        for field in ("body", "orelse", "finalbody"):
            body = getattr(node, field, None)
            if not isinstance(body, list):
                continue
            previous_end = getattr(node, "lineno", 0)
            run: tuple[int, int] | None = None
            for statement in body:
                if isinstance(statement, IMPORTS):
                    run = (run[0] if run else previous_end, statement.end_lineno)
                elif run:
                    blocks.append(run)
                    run = None
                previous_end = statement.end_lineno
            if run:
                blocks.append(run)
    return ["\n".join(lines[start:end]).strip("\n") for start, end in sorted(blocks)]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--ruff", type=Path, required=True)
    parser.add_argument("--xfmt", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--show", type=int, default=0)
    options = parser.parse_args()
    ruff, xfmt = options.ruff.resolve(), options.xfmt.resolve()
    roots = {name: options.work.resolve() / name for name in ("ours", "theirs")}
    for name, root in roots.items():
        for project in copy_projects(options.corpus, root, SUFFIXES, "pyproject.toml"):
            commands = [[xfmt, "."]] if name == "ours" else [[ruff, *FIX]]
            for command in [*commands, [ruff, *FORMAT]]:
                if guarded(command, project) is None:
                    print(f"oracle failed: {project.name}")
    counts = dict.fromkeys(("files", "same files", "blocks", "same blocks"), 0)
    shown = 0
    for file in each_file(roots["ours"], SUFFIXES):
        try:
            ours, theirs = (
                import_blocks((root / file).read_text(encoding="utf-8")) for root in roots.values()
            )
        except (SyntaxError, UnicodeDecodeError, ValueError, RecursionError):
            continue
        if not theirs and not ours:
            continue
        counts["files"] += 1
        counts["same files"] += ours == theirs
        counts["blocks"] += len(theirs)
        matcher = difflib.SequenceMatcher(None, ours, theirs, autojunk=False)
        counts["same blocks"] += sum(match.size for match in matcher.get_matching_blocks())
        if ours != theirs and shown < options.show:
            shown += 1
            print(f"=== {file}")
            pair = ("\n\n\n".join(blocks).splitlines() for blocks in (theirs, ours))
            print("\n".join(difflib.unified_diff(*pair, "ruff", "xfmt", lineterm="", n=2)))
    print(counts)


if __name__ == "__main__":
    main()
