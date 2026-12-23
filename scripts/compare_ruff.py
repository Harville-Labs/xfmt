"""Compare xfmt's Python rules with their Ruff equivalents, line by line.

Usage: compare_ruff.py CORPUS --ruff PATH [--xfmt PATH] [--rule NAME] [--show N]
"""

import argparse
import json
import random
import re
import subprocess
from collections import defaultdict
from pathlib import Path

EQUIVALENTS = {
    "unused-import": ["F401"],
    "unused-variable": ["F841", "F842"],
    "undefined-name": ["F821"],
    "undefined-export": ["F822"],
    "redefinition": ["F811"],
    "star-import": ["F403"],
    "mutable-default": ["B006"],
    "singleton-comparison": ["E711", "E712"],
    "literal-identity": ["F632"],
    "nan-comparison": ["PLW0177"],
    "negated-operator": ["E713", "E714"],
    "empty-f-string": ["F541"],
    "tuple-condition": ["F631", "F634"],
    "duplicate-key": ["F601", "F602", "B033"],
    "unreachable": ["PLW0101"],
    "finally-exit": ["B012"],
    "raise-not-implemented": ["F901"],
    "self-assignment": ["PLW0127"],
    "useless-expression": ["B015", "B018"],
    "same-operands": ["PLR0124"],
    "useless-catch": ["TRY203"],
    "missing-raise": ["PLW0133"],
    "raised-text": ["B016"],
    "missing-interpolation": ["RUF027"],
    "format-arguments": ["F50", "F52", "PLE1205", "PLE1206"],
    "loop-mutation": ["B909"],
    "loop-closure": ["B023"],
    "unclosed-file": ["SIM115"],
    "strip-characters": ["B005", "PLE1310"],
    "blocking-request": ["ASYNC210", "ASYNC221"],
    "blocking-sleep": ["ASYNC251"],
    "dangling-task": ["RUF006"],
    "naive-utc": ["DTZ003", "DTZ004"],
    "broad-raises": ["B017"],
    "shell-injection": ["S602", "S604", "S605"],
    "dynamic-code": ["S102", "S307"],
    "sql-injection": ["S608"],
    "unsafe-load": ["S301", "S302", "S506"],
    "unverified-tls": ["S323", "S501"],
    "predictable-file": ["S306"],
    "weak-random": ["S311"],
}

FINDING = re.compile(r"^(?P<file>.+?):(?P<line>\d+):\d+ (?P<rule>[a-z-]+): ")

Place = tuple[str, int]
Span = tuple[str, range]


def xfmt_places(output: str) -> dict[str, set[Place]]:
    found = defaultdict(set)
    for text in output.splitlines():
        if match := FINDING.match(text):
            found[match["rule"]].add((match["file"], int(match["line"])))
    return found


def ruff_places(
    output: str, rule_of_code: dict[str, str]
) -> tuple[dict[str, list[Span]], set[str]]:
    found = defaultdict(list)
    unparsed = set()
    for text in output.splitlines():
        finding = json.loads(text)
        if rule := rule_of_code.get(finding["code"]):
            lines = range(finding["location"]["row"], finding["end_location"]["row"] + 1)
            found[rule].append((finding["filename"], lines))
        else:
            unparsed.add(finding["filename"])
    return found, unparsed


def compare(mine: set[Place], theirs: list[Span]) -> tuple[set[Place], set[Place], set[Place]]:
    matched, missed = set(), set()
    for file, lines in theirs:
        here = {(file, line) for line in lines} & mine
        matched |= here
        if not here:
            missed.add((file, lines[0]))
    return matched, mine - matched, missed


def run(command: list[str]) -> str:
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    if result.returncode not in (0, 1):
        raise SystemExit(f"{command[0]} failed: {result.stderr[-2000:]}")
    return result.stdout


def show(title: str, places_to_show: list[Place], count: int) -> None:
    chosen = random.Random(0).sample(places_to_show, min(count, len(places_to_show)))
    print(f"\n{title} ({len(places_to_show)})")
    for file, line in sorted(chosen):
        lines = Path(file).read_text(errors="replace").split("\n")
        text = lines[line - 1].strip() if line <= len(lines) else ""
        print(f"  {file}:{line}: {text[:150]}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus")
    parser.add_argument("--ruff", default="ruff")
    parser.add_argument("--xfmt", default="target/release/xfmt")
    parser.add_argument("--rule", choices=EQUIVALENTS)
    parser.add_argument("--show", type=int, default=0)
    arguments = parser.parse_args()
    corpus = str(Path(arguments.corpus).resolve())
    rules = [arguments.rule] if arguments.rule else list(EQUIVALENTS)
    rule_of_code = {code: rule for rule in rules for code in EQUIVALENTS[rule]}

    ours = xfmt_places(run([arguments.xfmt, "--check", corpus]))
    ruff = [arguments.ruff, "check", "--isolated", "--no-cache", "--ignore-noqa"]
    ruff += ["--preview", "--no-respect-gitignore", "--exclude=", "--output-format", "json-lines"]
    ruff += ["--select", ",".join(rule_of_code), corpus]
    theirs, unparsed = ruff_places(run(ruff), rule_of_code)

    print(f"{'rule':24}{'both':>7}{'extra':>7}{'missed':>8}{'agree':>8}{'caught':>8}")
    for rule in rules:
        mine = {place for place in ours[rule] if place[0] not in unparsed}
        both, extra, missed = compare(mine, theirs[rule])
        agree = len(both) / len(mine) if mine else 1
        caught = len(both) / (len(both) + len(missed)) if both or missed else 1
        print(f"{rule:24}{len(both):7}{len(extra):7}{len(missed):8}{agree:8.1%}{caught:8.1%}")
        if arguments.show:
            show("extra", sorted(extra), arguments.show)
            show("missed", sorted(missed), arguments.show)
            print()
    skipped = sum(place[0] in unparsed for rule in rules for place in ours[rule])
    print(f"{len(unparsed)} files Ruff cannot parse were left out, with {skipped} xfmt findings.")


if __name__ == "__main__":
    main()
