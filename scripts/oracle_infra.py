"""Compares xfmt's HCL formatting with `terraform fmt`, and checks what it does to Dockerfiles.

Usage: uv run --no-project --python 3.13 python scripts/oracle_infra.py hcl|dockerfile CORPUS WORK \
    --guard GUARD [--sample N] [--seed N] [--show N] [--only TEXT]

GUARD runs a command under a memory limit. WORK keeps the oracle's output by file content, and both
of xfmt's outputs. Files that Terraform doesn't own go to HashiCorp's library instead. Dockerfiles
have no official layout, so only their meaning, their comments and a second run are checked.
"""

import argparse
import pathlib
import random
import re
import shutil
import subprocess
from collections import Counter

from oracle import ROOT
from oracle_config import oracle, report
from oracle_typescript import FAILED, batches, guarded, run_checker, run_xfmt

TERRAFORM = re.compile(r"\.(tf|tfvars|tf(test|mock|query)\.hcl)$")
DOCKERFILE = re.compile(r"(^|\.)(Dockerfile|Containerfile|dockerfile|containerfile)$")
DOCKERFILE_VARIANT = re.compile(r"^(Dockerfile|Containerfile)\.")


def language(path: pathlib.Path) -> str | None:
    if path.suffix in {".tf", ".tfvars", ".hcl"}:
        return None if path.name.endswith(".lock.hcl") else "hcl"
    is_dockerfile = DOCKERFILE.search(path.name) or DOCKERFILE_VARIANT.match(path.name)
    return "dockerfile" if is_dockerfile else None


def build(options: argparse.Namespace) -> pathlib.Path:
    binary = options.work.parent / "bin/infra_meaning"
    command = ["go", "build", "-p", "2", "-o", binary, "."]
    subprocess.run(command, cwd=pathlib.Path(__file__).parent / "infra_meaning", check=True)
    return binary


def fill_cache(options: argparse.Namespace, files: list[pathlib.Path]) -> None:
    folder = options.work / "scratch" / files[0].name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    is_plain = files[0].suffix == ".plain"
    names = [f"{index}.tf" for index in range(len(files))]
    for name, file in zip(names, files, strict=True):
        (folder / name).write_bytes(file.read_bytes().replace(b"\r\n", b"\n"))
    command = [options.binary, "format", *names] if is_plain else ["terraform", "fmt", *names]
    result = guarded(options, command, cwd=folder, errors="replace")
    text = re.sub(r"\x1b\[\d*m", "", result.stdout + result.stderr)
    failed = set(re.findall(r"(?:on |failed\t)(\d+\.tf)", text))
    if result.returncode in (124, 137):
        failed = set(names)
    for name, file in zip(names, files, strict=True):
        output = FAILED if name in failed else (folder / name).read_bytes()
        (options.work / "oracle" / file.name).write_bytes(output)
    shutil.rmtree(folder)


def expected(options: argparse.Namespace, sources: dict[str, bytes]) -> dict[str, bytes | None]:
    outputs = {}
    for suffix, is_terraform in ((".tf", True), (".plain", False)):
        chosen = {
            f"{file}{suffix}": text
            for file, text in sources.items()
            if bool(TERRAFORM.search(file)) == is_terraform
        }
        found = oracle(options, chosen, fill_cache)
        outputs |= {file.removesuffix(suffix): text for file, text in found.items()}
    return outputs


def meanings(options: argparse.Namespace, files: list[str]) -> dict[str, str]:
    lines = [f"{file}\t{options.corpus / file}\t{options.work / 'hug' / file}" for file in files]
    statuses = {}
    for batch in batches(lines):
        found = run_checker(options, [options.binary, options.language], batch)
        statuses |= dict(reversed(line.split("\t")) for line in found)
    return statuses


def check_dockerfiles(options: argparse.Namespace, sources: dict[str, bytes]) -> None:
    files = [*sources]
    states = run_xfmt(options, files, "hug", "hug")
    found = meanings(options, files)
    changed = sum(
        (options.work / "hug" / file).read_bytes() != text for file, text in sources.items()
    )
    print(f"files: {len(files)}, changed: {changed}")
    for title, statuses in (("xfmt", states), ("meaning", found)):
        print(
            f"{title}: {dict(Counter(re.sub(r':\d+:', '', state) for state in statuses.values()))}"
        )
        bad = [
            f"  {state}: {file}" for file, state in statuses.items() if state not in ("ok", "same")
        ]
        print("\n".join(bad[: options.show]))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("language", choices=("hcl", "dockerfile"))
    parser.add_argument("corpus", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--guard", type=pathlib.Path, required=True)
    parser.add_argument("--sample", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--show", type=int, default=15)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    for name in ("corpus", "work", "guard"):
        setattr(options, name, getattr(options, name).resolve())
    options.work.mkdir(parents=True, exist_ok=True)
    options.binary = build(options)
    cargo = ["cargo", "build", "--quiet", "-j2", "--profile", "oracle", "--example", "format_tree"]
    subprocess.run([*cargo, "-p", "xfmt_format"], cwd=ROOT, check=True)
    paths = [path for path in options.corpus.rglob("*") if path.is_file()]
    names = (str(p.relative_to(options.corpus)) for p in paths if language(p) == options.language)
    files = sorted(name for name in names if options.only in name)
    if options.sample and options.sample < len(files):
        files = random.Random(options.seed).sample(files, options.sample)
    sources = {file: (options.corpus / file).read_bytes() for file in files}
    if options.language == "dockerfile":
        check_dockerfiles(options, sources)
        return
    report(options, "terraform fmt", sources, expected(options, sources), meanings)


if __name__ == "__main__":
    main()
