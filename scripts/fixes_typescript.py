"""Check that fixing imports, declarations and caught errors never changes what a script does.

Usage: fixes_typescript.py CORPUS --modules NODE_MODULES --bundler NODE_MODULES --plain PATH
    --xfmt PATH --work FOLDER

The two folders hold the `typescript` and the `esbuild` package. `--plain` is an xfmt without
fixes, so that only the fixes differ between the two copies of the corpus. esbuild compiles both
versions of each file. Each run of imports must load the same modules and bind the same names to
the same things, apart from names that nothing uses. A caught error may go only if its block never
mentions it. All other statements must be the same, and
esbuild must find no new assignment to a constant. A second run must change nothing, and files that
no fix applies to must be equal byte for byte.
"""

import argparse
import json
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from fixes_corpus import copy_projects, each_file, guarded, over_files
from guarded import WORKERS

SUFFIXES = (".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs", ".svelte", ".vue")
READER = Path(__file__).parent / "fixes_meaning.cjs"
BATCH = 100
FIXED_RULES = ("unused-import", "unsorted-imports", "prefer-const", "unused-variable")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("--modules", "--bundler", "--plain", "--xfmt", "--work"):
        parser.add_argument(name, type=Path, required=True)
    parser.add_argument("corpus", type=Path)
    options = parser.parse_args()
    work, xfmt = options.work.resolve(), options.xfmt.resolve()
    before, after = work / "before", work / "after"
    for root in (before, after):
        copy_projects(options.corpus, root, SUFFIXES, "tsconfig.json")
    files = each_file(before, SUFFIXES)
    failed = over_files([options.plain.resolve()], before, files)
    reported = set()
    for at in range(0, len(files), BATCH):
        for line in (
            guarded([xfmt, "--check", *files[at : at + BATCH]], before) or ""
        ).splitlines():
            if any(f" {rule}: " in line for rule in FIXED_RULES):
                reported.add(line.split(":")[0])
    failed += over_files([xfmt], after, files)
    fixed = {file: (after / file).read_bytes() for file in files}
    failed += over_files([xfmt], after, files)
    problems = [f"killed: {file}" for file in failed]
    problems += [
        f"unstable: {file}" for file in files if (after / file).read_bytes() != fixed[file]
    ]
    changed = [file for file in files if (before / file).read_bytes() != fixed[file]]
    problems += [f"changed without a finding: {file}" for file in changed if file not in reported]

    def compare(batch: list[str]) -> list:
        command = ["node", READER, options.modules.resolve(), options.bundler.resolve()]
        output = guarded([*command, before, after, *batch], work)
        if output is None:
            return [[file, "oracle failed"] for file in batch]
        return [json.loads(line) for line in output.splitlines()]

    batches = [changed[at : at + BATCH] for at in range(0, len(changed), BATCH)]
    with ThreadPoolExecutor(WORKERS) as pool:
        results = [result for part in pool.map(compare, batches) for result in part]
    problems += [f"{file}: {difference}" for file, difference in results if difference]
    print("\n".join(problems))
    kinds = Counter(Path(file).suffix for file in changed)
    print(f"{len(files)} files, {len(changed)} fixed, {len(results)} compared, {dict(kinds)}")
    print(f"{len(problems)} problems")


if __name__ == "__main__":
    main()
