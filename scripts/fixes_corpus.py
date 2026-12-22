"""Copies a corpus so that fixes can be applied to it, one folder per top-level package."""

import os
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from guarded import GUARD, WORKERS

MAX_BYTES = 1_000_000
BATCH = 200
KILLED = (124, 137)


def copy_projects(corpus: Path, target: Path, suffixes: tuple[str, ...], marker: str) -> list[Path]:
    """Copies every package into a project of its own, so that only its own modules are its own.

    Symbolic links and files over 1 MB are left out. `marker` is an empty file at each root.
    """
    shutil.rmtree(target, ignore_errors=True)
    projects = []
    for package in sorted(corpus.iterdir()):
        files = [package] if package.is_file() else sorted(package.rglob("*"))
        chosen = [
            file
            for file in files
            if file.suffix in suffixes
            and file.is_file()
            and not file.is_symlink()
            and file.stat().st_size <= MAX_BYTES
        ]
        if not chosen:
            continue
        project = target / package.name
        for file in chosen:
            copy = project / file.relative_to(corpus)
            copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, copy)
        (project / marker).touch()
        projects.append(project)
    return projects


def guarded(command: list, folder: Path) -> str | None:
    """Runs one command in a folder and returns its output, or None if it was killed."""
    guard = [GUARD, "--gb", "1.5", "--seconds", "60", "--"]
    environment = {**os.environ, "BIOME_THREADS": "1"}
    result = subprocess.run(
        [*guard, *command], cwd=folder, env=environment, capture_output=True, text=True
    )
    return None if result.returncode in KILLED else result.stdout


def over_files(command: list, folder: Path, files: list[str]) -> list[str]:
    """Runs a command over files in batches and returns the files that got it killed."""

    def run(batch: list[str]) -> list[str]:
        if guarded([*command, *batch], folder) is not None:
            return []
        if len(batch) == 1:
            return batch
        middle = len(batch) // 2
        return run(batch[:middle]) + run(batch[middle:])

    batches = [files[at : at + BATCH] for at in range(0, len(files), BATCH)]
    with ThreadPoolExecutor(WORKERS) as pool:
        return [file for failed in pool.map(run, batches) for file in failed]


def each_file(root: Path, suffixes: tuple[str, ...]) -> list[str]:
    files = (file for file in root.rglob("*") if file.suffix in suffixes and file.is_file())
    return sorted(str(file.relative_to(root)) for file in files)
