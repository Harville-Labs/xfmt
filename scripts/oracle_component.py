"""Compares how xfmt formats the scripts in Svelte or Vue files with how Prettier does.

Usage: uv run --no-project --python 3.13 python scripts/oracle_component.py CORPUS WORK \
    --framework svelte|vue --modules NODE_MODULES --guard GUARD [--sample N] [--seed N] [--show N]

NODE_MODULES holds Prettier, prettier-plugin-svelte, svelte, @vue/compiler-sfc, Biome and
`typescript`. The compilers find the scripts, so nothing here trusts xfmt's own reader. WORK keeps
Prettier's output by file content.
"""

import argparse
import pathlib
import random
import shutil
import subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

import oracle_typescript as typescript
from oracle import ROOT, percent

WORKERS = 2
FAILED = b"\0failed"
SCRIPTS = {"svelte": ("module", "instance"), "vue": ("script", "scriptSetup")}
INDENT = {"svelte": 2, "vue": 0}
WIDTH = 100


def run_node(options: argparse.Namespace, action: str, rows: list[str]) -> dict[str, str]:
    script = pathlib.Path(__file__).with_name("component.cjs")

    def run(batch: list[str]) -> dict[str, str]:
        command = ["node", "--max-old-space-size=1100", script, options.modules, action]
        result = typescript.guarded(options, command, input="\n".join(batch))
        if result.returncode == 0:
            lines = (line.split("\t") for line in result.stdout.splitlines())
            return {name: status for status, name in lines}
        if len(batch) == 1:
            return {batch[0].split("\t")[0]: "failed: killed or crashed"}
        middle = len(batch) // 2
        return run(batch[:middle]) | run(batch[middle:])

    statuses = {}
    with ThreadPoolExecutor(WORKERS) as pool:
        for found in pool.map(run, typescript.batches(rows)):
            statuses |= found
    return statuses


def prettier(options: argparse.Namespace, files: list[str]) -> set[str]:
    """Writes Prettier's output to `expected` and returns the files it formats."""
    cache = options.work / "prettier"
    cache.mkdir(exist_ok=True)
    names, rows = {}, {}
    for file in files:
        source = options.corpus / file
        name = typescript.key(source.read_bytes(), source.suffix)
        names[file] = name
        if not (cache / name).exists():
            rows[name] = f"{name}\t{source}\t{cache / name}"
    for name, status in run_node(options, "format", [*rows.values()]).items():
        if status != "ok":
            (cache / name).write_bytes(FAILED)
    formatted = set()
    for file, name in names.items():
        text = (cache / name).read_bytes()
        if text != FAILED:
            formatted.add(file)
            target = options.work / "expected" / file
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(text)
    return formatted


def split(options: argparse.Namespace, tree: pathlib.Path, name: str, files: list[str]) -> dict:
    output = options.work / "blocks" / name
    shutil.rmtree(output, ignore_errors=True)
    return run_node(options, "split", [f"{file}\t{tree / file}\t{output / file}" for file in files])


def scripts(options: argparse.Namespace, name: str, file: str) -> dict[str, bytes]:
    folder = options.work / "blocks" / name / file
    return {path.name: path.read_bytes() for path in folder.iterdir() if path.name != "outside"}


def biome_agrees(options: argparse.Namespace, blocks: list[str]) -> set[str]:
    """Finds the scripts that Biome lays out as xfmt does, so that Prettier differs from both."""
    typescript.BIOME["formatter"]["lineWidth"] = WIDTH - INDENT[options.framework]
    settings = argparse.Namespace(**{**vars(options), "work": options.work / "biome"})
    settings.work.mkdir(exist_ok=True)
    source = options.work / "blocks/source"
    outputs = typescript.biome(settings, {block: (source / block).read_bytes() for block in blocks})

    def lines(text: bytes) -> list[bytes]:
        return [line.strip() for line in text.strip().splitlines()]

    ours = options.work / "blocks/ours"
    return {
        block
        for block, text in outputs.items()
        if text is not None and lines(text) == lines((ours / block).read_bytes())
    }


def options_from_command_line() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--framework", choices=SCRIPTS, required=True)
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
    small = [
        file
        for file in files
        if (options.corpus / file).stat().st_size <= typescript.LARGEST
    ]

    shutil.rmtree(options.work / "expected", ignore_errors=True)
    formatted = prettier(options, small)
    ours = typescript.run_xfmt(options, files, "ours", "oracle")
    hug = typescript.run_xfmt(options, files, "hug", "hug")
    read = split(options, options.corpus, "source", files)
    known = [file for file, status in read.items() if status == "ok"]
    trees = {"ours": options.work / "ours", "hug": options.work / "hug"}
    problems = {}
    for name, tree in trees.items():
        for file, status in split(options, tree, name, known).items():
            if status != "ok":
                problems[file] = f"the compiler rejects the output: {status}"
    comparable = [file for file in known if file in formatted]
    expected = split(options, options.work / "expected", "expected", comparable)
    comparable = [file for file in comparable if expected[file] == "ok"]

    changed = []
    for file in known:
        if file in problems:
            continue
        folder = options.work / "blocks"
        for name in trees:
            outside = [(folder / tree / file / "outside").read_bytes() for tree in ("source", name)]
            if outside[0] != outside[1]:
                problems[file] = "text outside the scripts changed"
        old, new = scripts(options, "source", file), scripts(options, "hug", file)
        for name, text in old.items():
            if text != new.get(name):
                if name.endswith(".other"):
                    problems[file] = "a script in another language changed"
                changed.append(f"{file}/{name}")
    settings = {**vars(options), "corpus": options.work / "blocks/source"}
    settings["work"] = options.work / "blocks"
    found = typescript.meanings(argparse.Namespace(**settings), changed)

    identical, total, mismatched, lines, equal_lines = 0, 0, [], 0, 0
    for file in comparable:
        if file in problems or hug[file].startswith("unformattable"):
            continue
        wanted, actual = scripts(options, "expected", file), scripts(options, "ours", file)
        for name, text in wanted.items():
            block = actual.get(name, b"").replace(b"\r\n", b"\n")
            if name.endswith(".other") or not text.strip():
                continue
            total += 1
            identical += block == text
            common = Counter(text.splitlines()) & Counter(block.splitlines())
            lines += len(text.splitlines())
            equal_lines += sum(common.values())
            if block != text:
                mismatched.append(f"{file}/{name}")
    agreed = biome_agrees(options, mismatched)

    refused = {file: hug[file] for file in comparable if hug[file].startswith("unformattable")}
    print(f"files: {len(files)}, larger than 1 MB and not compared: {len(files) - len(small)}")
    print(f"the compiler reads: {len(known)}, and Prettier formats: {len(comparable)}")
    print(f"scripts identical to Prettier, apart from hugging: {percent(identical, total)}")
    print(f"  or to Biome: {percent(identical + len(agreed), total)}")
    print(f"lines matching: {percent(equal_lines, lines)}")
    print(f"unformattable: {percent(len(refused), len(comparable))}")
    print(f"scripts changed: {len(changed)}")
    for meaning, times in sorted(Counter(found.values()).items()):
        print(f"  {meaning}: {times}")
    for name in ("unstable", "crashed"):
        bad = [file for file in files if name in (hug[file], ours[file])]
        print(f"{name}: {len(bad)}")
        print("".join(f"  {file}\n" for file in bad[: options.show]), end="")
    print(f"other problems: {len(problems)}")
    for file, problem in [*problems.items()][: options.show]:
        print(f"  {problem}: {file}")
    for block, meaning in found.items():
        if meaning not in ("same", "unparseable"):
            print(f"  {meaning}: {block}")
    unread = {file for file in files if file not in set(known)}
    print(f"changed although the compiler cannot read them: {count_changed(options, unread)}")
    reasons = Counter(status.split(": ", 1)[1] for status in refused.values())
    for reason, times in reasons.most_common(options.show):
        example = next(file for file, status in refused.items() if status.endswith(reason))
        print(f"  {times} x {reason}: {example}:{refused[example].split(':')[1]}")
    (options.work / "mismatched").write_text(
        "\n".join(block for block in mismatched if block not in agreed)
    )


def count_changed(options: argparse.Namespace, files: set[str]) -> int:
    pairs = ((options.corpus / file, options.work / "hug" / file) for file in files)
    return sum(before.read_bytes() != after.read_bytes() for before, after in pairs)


if __name__ == "__main__":
    main()
