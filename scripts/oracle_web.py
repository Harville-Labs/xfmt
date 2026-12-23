"""Compares xfmt's JSON and CSS formatting with Prettier's or Biome's.

Usage: uv run --no-project --python 3.13 python scripts/oracle_web.py json|css prettier|biome \
    CORPUS WORK --tools TOOLS --modules MODULES --guard GUARD [--sample N] [--seed N] [--show N] \
    [--only TEXT]

TOOLS holds `node_modules` with prettier and biome, and MODULES the parsers that check the
meaning: jsonc-parser and json5, or lightningcss, esbuild and postcss. GUARD runs a command under a
memory limit. WORK keeps the oracle's output by file content, so give each oracle its own. `ours`
in it has the oracle's layout, and `hug` is what xfmt ships.
"""

import argparse
import hashlib
import json
import os
import pathlib
import random
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor

from oracle import ROOT
from oracle_config import report
from oracle_typescript import BIOME, FAILED, LARGEST, WORKERS, batches, guarded

DATA = {".json", ".jsonc", ".json5", ".webmanifest", ".code-workspace"}
NAMES = {".babelrc", ".eslintrc", ".jshintrc", ".nycrc", ".prettierrc", ".swcrc"}
MARKER = b"\n\n\n\n"
PARSERS = {
    "json": {"parser": {"allowComments": True, "allowTrailingCommas": True}},
    "css": {"parser": {"tailwindDirectives": True, "cssModules": True}},
}


def is_wanted(path: pathlib.Path, language: str) -> bool:
    if language == "css":
        return path.suffix == ".css"
    return path.suffix in DATA or path.name in NAMES


def is_left_alone(path: pathlib.Path, source: bytes, language: str) -> bool:
    """Whether xfmt never touches the file: a lockfile, or long lines from a program."""
    if language == "css":
        lines = source.count(b"\n") + 1
        ends = source.count(b"{") + source.count(b";")
        return ".min." in path.name or (len(source) > 200 * lines and ends > 4 * lines)
    line = source.strip()
    return "-lock" in path.name or (b"\n" not in line and len(line.decode(errors="replace")) > 100)


def key(name: str, source: bytes) -> str:
    return hashlib.sha256(name.encode() + b"\0" + source).hexdigest()


def format_batch(options: argparse.Namespace, batch: list[tuple[str, str, bytes]]) -> None:
    """Formats sources the cache lacks. Blank lines at the end show which files were rewritten."""
    folder = options.work / "scratch" / batch[0][0]
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    names = [name.replace("biome.", "settings.") for _, name, _ in batch]
    paths = [folder / str(index) / name for index, name in enumerate(names)]
    for path, (_, _, source) in zip(paths, batch, strict=True):
        path.parent.mkdir()
        path.write_bytes(source + MARKER)
    if options.oracle == "biome":
        settings = {**BIOME, options.language: PARSERS[options.language]}
        (folder / "biome.json").write_text(json.dumps(settings))
        command = [options.tools / "node_modules/.bin/biome", "format", "--write"]
        command += ["--max-diagnostics=none", "."]
    else:
        prettier = options.tools / "node_modules/prettier/bin/prettier.cjs"
        command = ["node", "--max-old-space-size=1000", prettier, "--write", "--print-width=100"]
        command += ["--trailing-comma=none", "--log-level=error", "--no-config"]
        command += ["--no-editorconfig", f"--ignore-path={os.devnull}", *paths]
    result = guarded(options, command, cwd=folder)
    if result.returncode in (124, 137) and len(batch) > 1:
        shutil.rmtree(folder)
        middle = len(batch) // 2
        format_batch(options, batch[:middle])
        format_batch(options, batch[middle:])
        return
    for path, (digest, _, _) in zip(paths, batch, strict=True):
        output = path.read_bytes()
        has_failed = result.returncode in (124, 137) or output.endswith(MARKER)
        (options.work / "oracle" / digest).write_bytes(FAILED if has_failed else output)
    shutil.rmtree(folder)


def run_oracle(options: argparse.Namespace, sources: dict[str, bytes]) -> dict[str, bytes | None]:
    cache = options.work / "oracle"
    cache.mkdir(exist_ok=True)
    digests = {file: key(pathlib.Path(file).name, text) for file, text in sources.items()}
    missing = {
        digest: (digest, pathlib.Path(file).name, sources[file])
        for file, digest in digests.items()
        if not (cache / digest).exists()
    }
    with ThreadPoolExecutor(WORKERS) as pool:
        list(pool.map(lambda batch: format_batch(options, batch), batches([*missing.values()])))
    outputs = {file: (cache / digest).read_bytes() for file, digest in digests.items()}
    return {file: None if text == FAILED else text for file, text in outputs.items()}


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    """Checks every changed file, remembering the pairs that were found to be the same."""
    known = options.work.parent / f"meanings-{options.language}"
    seen = set(known.read_text().split("\n")) if known.exists() else set()
    scripts = pathlib.Path(__file__).parent
    checkers = [["node", "--max-old-space-size=1100", scripts / f"meaning_{options.language}.cjs"]]
    checkers[0].append(options.modules)
    if options.language == "json":
        python = ["uv", "run", "--no-project", "--python", "3.13", "python"]
        checkers.append([*python, scripts / "meaning_config.py", "json"])
    version = b"".join(pathlib.Path(checker[-2]).read_bytes() for checker in checkers)
    statuses, pending, digests = {}, [], {}
    for file in files:
        before, after = options.corpus / file, options.work / "hug" / file
        old, new = before.read_bytes(), after.read_bytes()
        digests[file] = hashlib.sha256(version + old + b"\0" + new).hexdigest()
        if old == new or digests[file] in seen:
            statuses[file] = "same"
        else:
            pending.append(f"{file}\t{before}\t{after}")

    def run(command: list, batch: list[str]) -> list[str]:
        result = guarded(options, command, input="\n".join(batch))
        if result.returncode == 0:
            return result.stdout.splitlines()
        if len(batch) == 1:
            return [f"checker failed\t{batch[0].split(chr(9))[0]}"]
        middle = len(batch) // 2
        return run(command, batch[:middle]) + run(command, batch[middle:])

    with ThreadPoolExecutor(WORKERS) as pool:
        for command in checkers:
            results = pool.map(lambda batch, c=command: run(c, batch), batches(pending))
            for line in (line for lines in results for line in lines):
                status, file = line.split("\t")
                if statuses.get(file, "same") in ("same", "unparseable"):
                    statuses[file] = (
                        status if status != "unparseable" else statuses.get(file, status)
                    )
    seen |= {digests[file] for file, status in statuses.items() if status == "same"}
    known.write_text("\n".join(sorted(seen)))
    return statuses


def options_from_command_line() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("language", choices=["json", "css"])
    parser.add_argument("oracle", choices=["prettier", "biome"])
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--tools", type=pathlib.Path, required=True)
    parser.add_argument("--modules", type=pathlib.Path, required=True)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "tools", "modules", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    return options


def main() -> None:
    options = options_from_command_line()
    options.work.mkdir(parents=True, exist_ok=True)
    build = ["cargo", "build", "--quiet", "-j2", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*build, "-p", "xfmt_format"], cwd=ROOT, check=True)
    paths = (path for path in options.corpus.rglob("*") if is_wanted(path, options.language))
    files = sorted(str(path.relative_to(options.corpus)) for path in paths if path.is_file())
    files = [file for file in files if re.search(options.only, file)]
    if options.sample and options.sample < len(files):
        files = random.Random(options.seed).sample(files, options.sample)
    sources = {file: (options.corpus / file).read_bytes() for file in files}
    left = {f for f in files if is_left_alone(pathlib.Path(f), sources[f], options.language)}
    print(f"left alone, so not compared: {len(left)}")
    comparable = {
        file: text for file, text in sources.items() if len(text) <= LARGEST and file not in left
    }
    outputs = run_oracle(options, comparable)
    report(options, options.oracle.title(), sources, outputs, meanings)


if __name__ == "__main__":
    main()
