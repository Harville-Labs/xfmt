"""Compare xfmt's TypeScript and JavaScript rules with their oxlint equivalents, line by line.

Usage: compare_oxlint.py CORPUS --oxlint PATH [--xfmt PATH] [--rule NAME] [--show N]

oxlint also reports unused parameters and imports as `no-unused-vars`. Those are left out.
"""

import argparse
import json
import re
from collections import defaultdict
from pathlib import Path

from compare_ruff import Span, compare, run, show, xfmt_places

EQUIVALENTS = {
    "unused-variable": "no-unused-vars",
    "same-operands": "no-self-compare",
    "useless-catch": "no-useless-catch",
    "duplicate-case": "no-dupe-else-if",
    "missing-return": "array-callback-return",
    "missing-interpolation": "no-template-curly-in-string",
}
OTHER_NAMES = re.compile(r"^Parameter|imported but never used")


def oxlint_places(output: str) -> dict[str, list[Span]]:
    rule_of_code = {code: rule for rule, code in EQUIVALENTS.items()}
    found = defaultdict(list)
    for finding in json.loads(output)["diagnostics"]:
        code = re.sub(r"^.*\((.*)\)$", r"\1", finding.get("code") or "")
        rule = rule_of_code.get(code)
        if rule and finding["labels"] and not OTHER_NAMES.search(finding["message"]):
            line = finding["labels"][0]["span"]["line"]
            found[rule].append((finding["filename"], range(line, line + 1)))
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus")
    parser.add_argument("--oxlint", default="oxlint")
    parser.add_argument("--xfmt", default="target/release/xfmt")
    parser.add_argument("--rule", choices=EQUIVALENTS)
    parser.add_argument("--show", type=int, default=0)
    arguments = parser.parse_args()
    corpus = str(Path(arguments.corpus).resolve())
    rules = [arguments.rule] if arguments.rule else list(EQUIVALENTS)
    ours = xfmt_places(run([arguments.xfmt, "--check", corpus]))
    oxlint = [arguments.oxlint, "--threads=2", "--no-ignore", "--disable-nested-config"]
    oxlint += ["--allow", "all", "-f", "json"]
    for rule in rules:
        oxlint += ["--deny", EQUIVALENTS[rule]]
    theirs = oxlint_places(run([*oxlint, corpus]))

    print(f"{'rule':24}{'both':>7}{'extra':>7}{'missed':>8}")
    for rule in rules:
        both, extra, missed = compare(ours[rule], theirs[rule])
        print(f"{rule:24}{len(both):7}{len(extra):7}{len(missed):8}")
        if arguments.show:
            show("extra", sorted(extra), arguments.show)
            show("missed", sorted(missed), arguments.show)


if __name__ == "__main__":
    main()
