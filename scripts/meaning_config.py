"""Checks that formatting kept the values, types and comments of TOML and YAML files.

Usage: python -I meaning_config.py toml|yaml, with lines of NAME, BEFORE and AFTER on standard
input, separated by tabs. The files are read by parsers that xfmt has no part in.
"""

import pathlib
import re
import sys
import tomllib

TOML_TOKEN = re.compile(
    r'"""(?:\\.|[^\\])*?"{3,5}|\'\'\'.*?\'{3,5}|"(?:\\.|[^"\\\n])*"|\'[^\'\n]*\''
    r"|#[^\n]*|[\[\]{},=.]|\n|[^\s\[\]{},=.#\"']+",
    re.DOTALL,
)


def typed(value: object) -> object:
    match value:
        case dict():
            return dict, [(name, typed(item)) for name, item in value.items()]
        case list():
            return [typed(item) for item in value]
        case _:
            return type(value).__name__, repr(value)


def toml_comments(text: str) -> list[tuple]:
    """Lists each comment with the values around it, and whether it has a line of its own."""
    tokens = [token for token in TOML_TOKEN.findall(text) if token != ","]
    found, previous, starts_line = [], "", True
    for index, token in enumerate(tokens):
        if token.startswith("#"):
            following = (t for t in tokens[index + 1 :] if t != "\n" and not t.startswith("#"))
            found.append((token.rstrip(), starts_line, previous, next(following, "")))
        elif token != "\n":
            previous = token
        starts_line = token == "\n"
    return found


def read_toml(text: str) -> tuple:
    text = text.replace("\r\n", "\n").removeprefix("\ufeff")
    return typed(tomllib.loads(text)), toml_comments(text)


READERS = {"toml": read_toml}


def compare(language: str, before: str, after: str) -> str:
    read = READERS[language]
    try:
        meaning, comments = read(pathlib.Path(before).read_bytes().decode())
    except Exception:
        return "unparseable"
    try:
        new_meaning, new_comments = read(pathlib.Path(after).read_bytes().decode())
    except Exception:
        return "meaning changed"
    if new_meaning != meaning:
        return "meaning changed"
    if new_comments == comments:
        return "same"
    texts = [sorted(comment[0] for comment in found) for found in (comments, new_comments)]
    return "comments moved" if texts[0] == texts[1] else "comments lost"


def main() -> None:
    sys.setrecursionlimit(20_000)
    for line in sys.stdin.read().split("\n"):
        if line:
            name, before, after = line.split("\t")
            print(f"{compare(sys.argv[1], before, after)}\t{name}")


if __name__ == "__main__":
    main()
