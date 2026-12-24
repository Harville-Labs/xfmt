"""Checks that formatting kept the values, types and comments of TOML and YAML files, and the
values of JSON files.

Usage: python -I meaning_config.py toml|yaml|json, with lines of NAME, BEFORE and AFTER on standard
input, separated by tabs. The files are read by parsers that xfmt has no part in.
"""

import json
import pathlib
import re
import sys
import tomllib
from collections.abc import Callable

try:
    import yaml
    from ruamel.yaml import YAML
    from ruamel.yaml.error import YAMLError
except ImportError:
    yaml = YAML = YAMLError = None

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


COMMENT = re.compile(r"(?:^|(?<=[ \t\n]))#[^\n]*")


def yaml_comments(text: str) -> list[tuple]:
    """Lists each comment with the values around it, and whether it has a line of its own."""
    parts, end = [], 0
    for token in yaml.scan(text, Loader=yaml.CSafeLoader):
        start = token.start_mark.index
        parts.extend(gap_comments(text, end, max(start, end)))
        end = max(end, token.end_mark.index)
        if isinstance(token, yaml.ScalarToken):
            parts.append(token.value)
            if token.style in ("|", ">"):
                header = text[start:].split("\n", 1)[0]
                parts.extend((found, False) for found in COMMENT.findall(header))
        elif isinstance(token, yaml.AnchorToken | yaml.AliasToken):
            parts.append(token.value)
        elif isinstance(token, yaml.DocumentStartToken | yaml.DocumentEndToken):
            parts.append(type(token).__name__)
    parts.extend(gap_comments(text, end, len(text)))
    found, previous = [], ""
    for index, part in enumerate(parts):
        if isinstance(part, tuple):
            following = (part for part in parts[index + 1 :] if isinstance(part, str))
            found.append((part[0].rstrip(), part[1], previous, next(following, "")))
        else:
            previous = part
    return found


def gap_comments(text: str, start: int, end: int) -> list[tuple[str, bool]]:
    comments = (match for match in COMMENT.finditer(text, start, end))
    return [
        (match[0], not text[text.rfind("\n", 0, match.start()) + 1 : match.start()].strip())
        for match in comments
    ]


def yaml_nodes(document: object) -> object:
    """Lists the nodes of a document with their tags. A node met before is a number."""
    seen = {}

    def visit(node: object) -> object:
        if node is None or id(node) in seen:
            return seen.get(id(node))
        seen[id(node)] = len(seen)
        value = node.value
        if isinstance(value, list):
            children = (child for item in value for child in pair(item))
            value = tuple(visit(child) for child in children)
        return type(node).__name__, str(node.tag), value

    def pair(item: object) -> tuple:
        return item if isinstance(item, tuple) else (item,)

    return visit(document)


def read_libyaml(text: str) -> tuple:
    nodes = [yaml_nodes(node) for node in yaml.compose_all(text, Loader=yaml.CSafeLoader)]
    events = [
        (type(event).__name__, getattr(event, "anchor", None))
        for event in yaml.parse(text, Loader=yaml.CSafeLoader)
    ]
    return nodes, events


def read_ruamel(text: str) -> list:
    return [yaml_nodes(node) for node in YAML(typ="safe", pure=True).compose_all(text)]


def attempt(read: Callable, text: str) -> object:
    try:
        return read(text)
    except (yaml.YAMLError, YAMLError, ValueError, RecursionError):
        return None


def compare_yaml(before: str, after: str) -> str:
    """Compares what each parser reads, if it can read the original."""
    texts = [text.replace("\r\n", "\n").removeprefix("\ufeff") for text in (before, after)]
    parsers = (read_libyaml, read_ruamel, yaml_comments)
    results = [[attempt(read, text) for text in texts] for read in parsers]
    if results[0][0] is None and results[1][0] is None:
        return "unparseable"
    if any(old is not None and old != new for old, new in results[:2]):
        return "meaning changed"
    old, new = (comments or [] for comments in results[2])
    return compare_comments(old, new)


def compare_toml(before: str, after: str) -> str:
    old, new = (attempt(read_toml, text) for text in (before, after))
    if old is None:
        return "unparseable"
    if new is None or old[0] != new[0]:
        return "meaning changed"
    return compare_comments(old[1], new[1])


def compare_comments(old: list[tuple], new: list[tuple]) -> str:
    if old == new:
        return "same"
    texts = [sorted(comment[0] for comment in found) for found in (old, new)]
    return "comments moved" if texts[0] == texts[1] else "comments lost"


def read_json(text: str) -> object:
    """Keeps the order of keys, repeated ones too, and the text of numbers."""
    keep = {"parse_int": str, "parse_float": str, "object_pairs_hook": tuple}
    return repr(json.loads(text.removeprefix("\ufeff"), **keep))


def compare_json(before: str, after: str) -> str:
    old = attempt(read_json, before)
    if old is None:
        return "unparseable"
    return "same" if attempt(read_json, after) == old else "meaning changed"


COMPARISONS = {"toml": compare_toml, "yaml": compare_yaml, "json": compare_json}


def main() -> None:
    sys.setrecursionlimit(20_000)
    compare = COMPARISONS[sys.argv[1]]
    for line in sys.stdin.read().split("\n"):
        if line:
            name, *paths = line.split("\t")
            texts = (attempt(bytes.decode, pathlib.Path(path).read_bytes()) for path in paths)
            before, after = texts
            status = "unparseable" if before is None else compare(before, after or "")
            print(f"{status}\t{name}")


if __name__ == "__main__":
    main()
