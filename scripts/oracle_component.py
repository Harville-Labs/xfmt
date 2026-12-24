"""Compares how xfmt formats Svelte or Vue files with how Prettier does.

Usage: uv run --no-project --python 3.13 python scripts/oracle_component.py CORPUS WORK \
    --framework svelte|vue --modules NODE_MODULES --guard GUARD [--sample N] [--seed N] [--show N]

NODE_MODULES holds Prettier, prettier-plugin-svelte, svelte, @vue/compiler-sfc and @babel/parser.
The compilers check that both layouts of xfmt keep the meaning of a file, so nothing here trusts
xfmt's own reader. The kind `adjusted` is the plugin for Svelte with the changes that xfmt makes on
purpose. WORK keeps Prettier's output by file content.
"""

import argparse
import difflib
import pathlib
import random
import re
import subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

import oracle_typescript as typescript
from oracle import ROOT, percent

WORKERS = 2
FAILED = b"\0failed"
KINDS = {"svelte": ("shipped", "adjusted"), "vue": ("shipped",)}
COPIED = re.compile(rb"<(style|i18n|docs|example-meta)\b[^>]*\blang=.(scss|sass|less|styl|json)")


def run_node(options: argparse.Namespace, name: str, rows: list[str]) -> dict[str, str]:
    script = pathlib.Path(__file__).with_name(name)
    command = ["node", "--max-old-space-size=1100", script, options.modules]
    with ThreadPoolExecutor(WORKERS) as pool:
        found = pool.map(
            lambda batch: typescript.run_checker(options, command, batch), typescript.batches(rows)
        )
        lines = (line.split("\t") for batch in found for line in batch)
        return {file: status for status, file in lines}


def prettier(options: argparse.Namespace, files: list[str], kind: str) -> dict[str, bytes]:
    """Returns Prettier's output for the files that it formats."""
    cache = options.work / f"prettier-{kind}"
    cache.mkdir(exist_ok=True)
    targets, rows = {}, {}
    for file in files:
        source = options.corpus / file
        name = typescript.key(source.read_bytes(), source.suffix)
        targets[file] = cache / name
        if not targets[file].exists():
            rows[name] = f"{name}\t{source}\t{cache / name}\t{kind}"
    for name, status in run_node(options, "component.cjs", [*rows.values()]).items():
        if status != "ok":
            (cache / name).write_bytes(FAILED)
    outputs = {file: target.read_bytes() for file, target in targets.items()}
    return {file: text for file, text in outputs.items() if text != FAILED}


def compare(options: argparse.Namespace, kind: str, expected: dict, ours: dict) -> None:
    identical, total, equal_lines, lines, different = 0, 0, 0, 0, []
    for file, text in expected.items():
        if ours[file] != "ok":
            continue
        actual = (options.work / "ours" / file).read_bytes().replace(b"\r\n", b"\n")
        total += 1
        identical += actual == text
        wanted = text.splitlines()
        matcher = difflib.SequenceMatcher(None, wanted, actual.splitlines(), autojunk=False)
        lines += len(wanted)
        equal_lines += sum(block.size for block in matcher.get_matching_blocks())
        if actual != text:
            different.append(file)
    print(f"files identical to Prettier, {kind}: {percent(identical, total)}")
    print(f"  lines matching: {percent(equal_lines, lines)}")
    known = {file for file in expected if COPIED.search((options.corpus / file).read_bytes())}
    known = {file for file in known if ours[file] == "ok"}
    if known:
        same = total - len(known) - len(set(different) - known)
        print(
            f"  without the files that have code xfmt copies: {percent(same, total - len(known))}"
        )
    print("".join(f"  {file}\n" for file in different[: options.show]), end="")


def options_from_command_line() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--framework", choices=KINDS, required=True)
    parser.add_argument("--modules", type=pathlib.Path, required=True)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    options = parser.parse_args()
    for name in ("corpus", "work", "modules", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    options.work /= options.framework
    return options


def main() -> None:
    options = options_from_command_line()
    options.work.mkdir(parents=True, exist_ok=True)
    build = ["cargo", "build", "--quiet", "-j2", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    paths = options.corpus.rglob(f"*.{options.framework}")
    files = sorted(str(path.relative_to(options.corpus)) for path in paths if path.is_file())
    if options.sample:
        files = random.Random(options.seed).sample(files, options.sample)
    small = [file for file in files if (options.corpus / file).stat().st_size <= typescript.LARGEST]
    styles = {"ours": "oracle", "hug": "hug"}
    trees = {
        name: typescript.run_xfmt(options, files, name, style) for name, style in styles.items()
    }

    print(f"files: {len(files)}, larger than 1 MB and not compared: {len(files) - len(small)}")
    for kind in KINDS[options.framework]:
        compare(options, kind, prettier(options, small, kind), trees["ours"])
    for name, statuses in trees.items():
        print(f"with the style {styles[name]}:")
        kinds = Counter(re.sub(r":\d+:", ":", status) for status in statuses.values())
        for status, times in kinds.most_common():
            print(f"  {status}: {times}")
        output = options.work / name
        rows = [
            f"{file}\t{options.corpus / file}\t{output / file}"
            for file, status in statuses.items()
            if status == "ok"
        ]
        meanings = run_node(options, "component_meaning.cjs", rows)
        for meaning, times in Counter(meanings.values()).most_common():
            print(f"  {meaning}: {times}")
        bad = [file for file, meaning in meanings.items() if not meaning.startswith("same")]
        bad += [file for file, status in statuses.items() if status != "ok"]
        print("".join(f"  {file}\n" for file in bad[: options.show]), end="")


if __name__ == "__main__":
    main()
