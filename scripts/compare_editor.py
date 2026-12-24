"""Checks that `xfmt --lsp` gives an editor what the command line gives.

Usage: uv run --no-project --python 3.13 python scripts/compare_editor.py XFMT WORK CORPUS... \
    [--sample N] [--seed N] [--edits N]

For a sample of each corpus it compares the diagnostics of the text as it is, the text after the
server's formatting edits, and the diagnostics after them. It leaves out the rules that compare
files, which an editor doesn't run. With `--edits` it first makes that many
rounds of random edits to each file, so a text that drifted from the editor's shows up too.
"""

import argparse
import pathlib
import random
import re
import shutil
import subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

from guarded import GUARD, WORKERS
from lsp_client import Editor, Text

BATCH = 100
MAX_SIZE = 1_000_000
EXTENSIONS = set("c cc cpp cxx h hh hpp hxx py pyi rs ts tsx mts cts js jsx mjs cjs".split())
EXTENSIONS |= set("yaml yml toml svelte vue sh bash json jsonc json5 css go swift".split())
EXTENSIONS |= set("tf tfvars hcl dockerfile Dockerfile".split())
WHOLE_MODULE = {"undefined-name", "redefinition", "unused-variable"}
FINDING = re.compile(r"\./(.+?):(\d+):(\d+) ([a-z0-9-]+): (.*)")
WHOLE_REPOSITORY = {
    "copied-code",
    "missing-module",
    "missing-export",
    "undeclared-package",
    "dead-code",
    "unused-file",
    "stale-setting",
}
PIECES = (
    "\n|\r\n|\r|\"|'|`|\"\"\"|'''|{|}|(|)|[|]|<|>|/*|*/|//|#|\\|\t|    |:|,|;|😀|é|\ufeff".split(
        "|"
    )
)
PIECES += ["# why\n", "import os\n", "---\n", "&a ", "*a ", "f'{", "${", 'R"(', "#if x\n", "\0"]


def read(path: pathlib.Path) -> str | None:
    try:
        return path.read_bytes().decode()
    except UnicodeDecodeError:
        return None


def is_known(path: pathlib.Path) -> bool:
    return path.suffix[1:] in EXTENSIONS or path.name.startswith(("Dockerfile", "Containerfile"))


def pick(corpus: pathlib.Path, count: int, seed: int) -> list[pathlib.Path]:
    files = (path for path in sorted(corpus.rglob("*")) if is_known(path))
    files = [path for path in files if path.is_file() and path.stat().st_size <= MAX_SIZE]
    return random.Random(seed).sample(files, min(count, len(files)))


def random_change(text: Text, chance: random.Random) -> dict:
    size = len(text.text)
    start = chance.randint(0, size)
    end = min(size, start + chance.choice([0, 0, 0, 1, 2, 10, 200]))
    start, end = (at - (text.text[at - 1 : at + 1] == "\r\n") for at in (start, end))
    copied = chance.randint(0, size)
    new = chance.choice([*PIECES, "", "", text.text[copied : copied + chance.randint(0, 40)]])
    span = {"start": text.position(start), "end": text.position(end)}
    text.replace(start, end, new)
    return {"range": span, "text": new}


def located(text: str, found: list[tuple[int, int, str, str]]) -> list[tuple[int, str, str]]:
    starts = [0, *(match.end() for match in re.finditer("\n", text))]
    return sorted((starts[line - 1] + column - 1, *rest) for line, column, *rest in found)


def diagnostics(text: Text, found: list[dict]) -> list[tuple[int, str, str]]:
    for problem in found:
        text.span(problem["range"])
    return sorted(
        (text.offset(problem["range"]["start"]), problem["code"], problem["message"])
        for problem in found
    )


def command_line(binary: pathlib.Path, folder: pathlib.Path, *flags: str) -> dict[str, list]:
    command = [GUARD, "--gb", "1.5", "--seconds", "60", "--", binary, *flags, "."]
    result = subprocess.run(command, cwd=folder, capture_output=True)
    if result.returncode > 1:
        raise RuntimeError(result.stderr.decode())
    findings: dict[str, list] = {}
    for line in result.stdout.decode().splitlines():
        name, row, column, rule, message = FINDING.fullmatch(line).groups()
        is_shared = rule in WHOLE_REPOSITORY or (rule in WHOLE_MODULE and name.endswith(".tf"))
        if not is_shared and not message.startswith("Not formatted."):
            findings.setdefault(name, []).append((int(row), int(column), rule, message))
    return findings


def edit(editor: Editor, name: str, text: Text, rounds: int, chance: random.Random) -> int:
    for version in range(2, rounds + 2):
        changes = [random_change(text, chance) for _ in range(chance.randint(1, 4))]
        editor.change(name, version, changes)
        if chance.random() < 0.1:
            editor.format(name)
    return rounds + 1


def check(
    options: argparse.Namespace, corpus: str, number: int, files: list[pathlib.Path]
) -> Counter:
    folder = options.work / f"{corpus}-{number}"
    shutil.rmtree(folder, ignore_errors=True)
    before, after = folder / "before", folder / "after"
    encoding = ["utf-16", "utf-8"][number % 2]
    chance = random.Random(f"{options.seed} {number}")
    counts, texts, answers = Counter(), {}, {}
    (before / ".git").mkdir(parents=True)
    for index, path in enumerate(files):
        text = read(path)
        if text is None:
            counts["not UTF-8"] += 1
            continue
        name = f"{index}/{path.parent.name}/{path.name}"
        (before / name).parent.mkdir(parents=True)
        (before / name).touch()
        texts[name] = Text(text, encoding)
    editor = Editor(options.xfmt, before, encoding)
    for name, text in texts.items():
        editor.open(name, text.text)
        version = edit(editor, name, text, options.edits, chance)
        first = diagnostics(text, editor.diagnostics(name, version))
        written = text.text
        changes = text.apply(editor.format(name))
        editor.change(name, version + 1, changes)
        second = diagnostics(text, editor.diagnostics(name, version + 1))
        answers[name] = (written, first, second)
        editor.close(name)
    if complaints := editor.quit():
        counts["complaints"] += 1
        print(f"{before}: {complaints}")
    for name, (written, _, _) in answers.items():
        (before / name).write_bytes(written.encode())
    shutil.copytree(before, after)
    unformatted, formatted = (
        command_line(options.xfmt, before, "--check"),
        command_line(options.xfmt, after),
    )
    for name, (written, first, second) in answers.items():
        ours, theirs = texts[name].text, (after / name).read_bytes().decode()
        checks = {
            "text differs": ours == theirs,
            "diagnostics differ": first == located(written, unformatted.get(name, [])),
            "diagnostics differ after formatting": second
            == located(theirs, formatted.get(name, [])),
        }
        wrong = [problem for problem, is_right in checks.items() if not is_right]
        counts["findings"] += len(first)
        counts["changed by formatting"] += theirs != written
        counts.update(wrong or ["same"])
        if wrong:
            print(f"{before / name}: {', '.join(wrong)}")
    return counts


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("xfmt", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("corpora", type=pathlib.Path, nargs="+")
    parser.add_argument("--sample", type=int, default=400)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--edits", type=int, default=0)
    options = parser.parse_args()
    options.xfmt = options.xfmt.resolve()
    options.work = options.work.resolve()
    with ThreadPoolExecutor(WORKERS) as pool:
        for corpus in options.corpora:
            files = pick(corpus, options.sample, options.seed)
            batches = [files[at : at + BATCH] for at in range(0, len(files), BATCH)]
            runs = [
                pool.submit(check, options, corpus.name, number, batch)
                for number, batch in enumerate(batches)
            ]
            total = sum((run.result() for run in runs), Counter())
            print(f"{corpus.name}: {len(files)} files, {dict(total)}", flush=True)


if __name__ == "__main__":
    main()
