"""Check that shortening Rust never changes what it means.

Usage: fixes_rust.py CORPUS --plain PATH --xfmt PATH --work FOLDER

`--plain` is an xfmt without fixes, so that only the fixes differ between the two copies of the
corpus. `rust_meaning` parses both versions of each file with syn. They must be equal apart from a
last `return`, a field that is named twice and `'static` in the type of a constant, and every
comment must still be there. A second run must change nothing.
"""

import argparse
import subprocess
from collections import Counter
from pathlib import Path

from fixes_corpus import copy_projects, each_file, over_files
from guarded import run_guarded

SUFFIXES = (".rs",)
CHECKER = Path(__file__).parent / "rust_meaning"
BATCH = 200


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    for name in ("--plain", "--xfmt", "--work"):
        parser.add_argument(name, type=Path, required=True)
    options = parser.parse_args()
    build = ["cargo", "build", "--quiet", "--release", "--locked", "-j2"]
    subprocess.run(build, cwd=CHECKER, check=True)
    work, xfmt = options.work.resolve(), options.xfmt.resolve()
    before, after = work / "before", work / "after"
    for root in (before, after):
        copy_projects(options.corpus, root, SUFFIXES, ".root")
    files = each_file(before, SUFFIXES)
    failed = over_files([options.plain.resolve()], before, files)
    failed += over_files([xfmt], after, files)
    fixed = {file: (after / file).read_bytes() for file in files}
    failed += over_files([xfmt], after, files)
    unstable = [file for file in files if (after / file).read_bytes() != fixed[file]]
    changed = [file for file in files if (before / file).read_bytes() != fixed[file]]
    command = [CHECKER / "target/release/rust_meaning", before, after, "--fixes"]
    statuses = run_guarded(command, changed, BATCH)
    for file in failed:
        print(f"killed: {file}")
    for file in unstable:
        print(f"unstable: {file}")
    for file, status in statuses.items():
        if status != "same":
            print(f"{status}: {file}")
    counts = dict(Counter(statuses.values()))
    print(f"{len(files)} files, {len(changed)} fixed, {len(unstable)} unstable, {counts}")


if __name__ == "__main__":
    main()
