"""Compare how xfmt and Ruff fix f-strings without placeholders and negated operators.

Usage: oracle_rewrites.py CORPUS --ruff PATH --plain PATH --xfmt PATH --work FOLDER [--show N]

One copy of the corpus goes through xfmt with its import fixes turned off. The other goes through
Ruff's fixes and then through `--plain`, an xfmt without fixes. The two must be equal.
"""

import argparse
import difflib
from pathlib import Path

from fixes_corpus import copy_projects, each_file, guarded

SUFFIXES = (".py", ".pyi")
FIX = ["check", "--isolated", "--no-cache", "--quiet", "--select", "F541,E713,E714", "--fix", "."]
IMPORT_RULES = ("unused-import", "unsorted-imports")
ALLOW = '[[allow]]\nrule = "{}"\npaths = ["**"]\nreason = "Only rewrites are compared."\n'


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    for name in ("--ruff", "--plain", "--xfmt", "--work"):
        parser.add_argument(name, type=Path, required=True)
    parser.add_argument("--show", type=int, default=0)
    options = parser.parse_args()
    ruff, plain, xfmt = (path.resolve() for path in (options.ruff, options.plain, options.xfmt))
    roots = {name: options.work.resolve() / name for name in ("before", "ours", "theirs")}
    commands = {"before": [[plain, "."]], "ours": [[xfmt, "."]]}
    commands["theirs"] = [[ruff, *FIX], [plain, "."]]
    for name, root in roots.items():
        for project in copy_projects(options.corpus, root, SUFFIXES, "pyproject.toml"):
            if name == "ours":
                allowed = "".join(ALLOW.format(rule) for rule in IMPORT_RULES)
                (project / "xfmt.toml").write_text(allowed)
            for command in commands[name]:
                if guarded(command, project) is None:
                    print(f"oracle failed: {project.name}")
    counts = dict.fromkeys(("files", "changed by either", "same"), 0)
    for file in each_file(roots["ours"], SUFFIXES):
        before, ours, theirs = ((root / file).read_bytes() for root in roots.values())
        counts["files"] += 1
        if before == ours == theirs:
            continue
        counts["changed by either"] += 1
        counts["same"] += ours == theirs
        if ours != theirs and options.show > 0:
            options.show -= 1
            print(f"=== {file}")
            pair = (text.decode(errors="replace").splitlines() for text in (theirs, ours))
            print("\n".join(difflib.unified_diff(*pair, "ruff", "xfmt", lineterm="", n=0)))
    print(counts)


if __name__ == "__main__":
    main()
