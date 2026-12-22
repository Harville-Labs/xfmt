"""Runs a command over batches of files under a memory and a time limit."""

import pathlib
import subprocess
from concurrent.futures import ThreadPoolExecutor

GUARD = pathlib.Path.home() / ".cache/xfmt/guard.py"
WORKERS = 2
KILLED = {124: "killed for time", 137: "killed for memory"}


def run_guarded(command: list, files: list[str], batch: int) -> dict[str, str]:
    """Feeds file names to the command, which prints a status, a tab and the name of each.

    A batch that is killed or crashes is split until the file that caused it is alone.
    """

    def run(names: list[str]) -> dict[str, str]:
        guard = [GUARD, "--gb", "1.5", "--seconds", "60", "--"]
        result = subprocess.run(
            [*guard, *command], input="\n".join(names), capture_output=True, text=True
        )
        if result.returncode == 0:
            lines = (line.split("\t") for line in result.stdout.splitlines() if line)
            return {name: status for status, name in lines}
        if len(names) == 1:
            return {names[0]: KILLED.get(result.returncode, "crashed")}
        middle = len(names) // 2
        return run(names[:middle]) | run(names[middle:])

    batches = [files[at : at + batch] for at in range(0, len(files), batch)]
    statuses: dict[str, str] = {}
    with ThreadPoolExecutor(WORKERS) as pool:
        for found in pool.map(run, batches):
            statuses |= found
    return statuses
