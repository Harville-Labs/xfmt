"""Compare how xfmt and Biome delete and sort TypeScript and JavaScript imports.

Usage: oracle_organize.py CORPUS --modules NODE_MODULES --xfmt PATH --work FOLDER [--show N]
    [--sort-only]

NODE_MODULES holds Biome and the `typescript` package. Both tools fix their own copy of the
corpus, in which every project has an empty `tsconfig.json`. `biome format` then formats both
copies, so that only the imports and the comments between them are compared.
"""

import argparse
import difflib
import json
import subprocess
from collections import Counter
from pathlib import Path

from fixes_corpus import copy_projects, each_file, over_files

SUFFIXES = (".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs", ".svelte", ".vue")
READER = Path(__file__).parent / "import_blocks.cjs"


def settings(*, deletes: bool) -> str:
    unused = {"noUnusedImports": {"level": "error", "fix": "unsafe"}} if deletes else {}
    return json.dumps(
        {
            "root": True,
            "files": {"maxSize": 10_000_000, "ignoreUnknown": True},
            "vcs": {"enabled": False},
            "assist": {
                "enabled": True,
                "actions": {"recommended": False, "source": {"organizeImports": "on"}},
            },
            "linter": {
                "enabled": deletes,
                "rules": {"recommended": False, "correctness": unused},
            },
            "html": {"experimentalFullSupportEnabled": True, "formatter": {"enabled": True}},
            "formatter": {
                "enabled": True,
                "lineWidth": 100,
                "indentStyle": "space",
                "indentWidth": 2,
            },
        }
    )


def import_blocks(modules: Path, root: Path, files: list[str]) -> dict[str, list[str] | None]:
    command = ["node", READER, modules]
    result = subprocess.run(
        command, cwd=root, input="\n".join(files), capture_output=True, text=True, check=True
    )
    return dict(json.loads(line) for line in result.stdout.splitlines())


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--modules", type=Path, required=True)
    parser.add_argument("--xfmt", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--show", type=int, default=0)
    parser.add_argument("--sort-only", action="store_true")
    options = parser.parse_args()
    modules, xfmt = options.modules.resolve(), options.xfmt.resolve()
    biome = modules / ".bin/biome"
    work = options.work.resolve()
    ours, theirs = work / "ours", work / "theirs"
    for root in (ours, theirs):
        copy_projects(options.corpus, root, SUFFIXES, "tsconfig.json")
        (root / "biome.json").write_text(settings(deletes=not options.sort_only))
        if options.sort_only:
            allow = '[[allow]]\nrule = "unused-import"\npaths = ["**"]\nreason = "Sort only."\n'
            (root / "xfmt.toml").write_text(allow)
    files = each_file(ours, SUFFIXES)
    quiet = ["--max-diagnostics=none", "--write"]
    failed = over_files([xfmt], ours, files)
    failed += over_files([biome, "format", *quiet], ours, files)
    failed += over_files([biome, "check", "--unsafe", *quiet], theirs, files)
    for file in failed:
        print(f"oracle failed: {file}")
    readable = [file for file in files if file not in set(failed)]
    mine = import_blocks(modules, ours, readable)
    other = import_blocks(modules, theirs, readable)
    counts: Counter[str] = Counter()
    shown = 0
    for file in readable:
        left, right = mine[file], other[file]
        if left is None or right is None or not (left or right):
            continue
        kind = Path(file).suffix
        matcher = difflib.SequenceMatcher(None, left, right, autojunk=False)
        same = sum(match.size for match in matcher.get_matching_blocks())
        for group in (kind, "all"):
            counts[f"{group} files"] += 1
            counts[f"{group} same files"] += left == right
            counts[f"{group} blocks"] += len(right)
            counts[f"{group} same blocks"] += same
        if left != right and shown < options.show:
            shown += 1
            print(f"=== {file}")
            pair = ("\n\n\n".join(blocks).splitlines() for blocks in (right, left))
            print("\n".join(difflib.unified_diff(*pair, "biome", "xfmt", lineterm="", n=2)))
    for name, count in sorted(counts.items()):
        print(f"{name}: {count}")


if __name__ == "__main__":
    main()
