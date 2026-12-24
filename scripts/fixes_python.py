"""Check that xfmt's Python fixes change nothing but what they should.

Usage: fixes_python.py CORPUS --ruff PATH --plain PATH --xfmt PATH --work FOLDER

`plain` is a build of xfmt that only formats, from before it could fix anything. Both builds write
their own copy of the corpus. For every file, Python's own parser reads both versions. Apart from
imports, `pass`, and the rewrites that xfmt has rules for, the syntax trees must be equal. The scope
of an import that is gone must not read its name, each run of imports must bind the same names to
the same things, and every comment and docstring must still be there. Ruff must find no undefined
name that it did not find before, and a second run must change nothing.
"""

import argparse
import ast
import io
import json
import re
import shutil
import sys
import tokenize
import warnings
from collections import Counter
from pathlib import Path

from fixes_corpus import copy_projects, each_file, guarded

SUFFIXES = (".py", ".pyi")
IMPORTS = (ast.Import, ast.ImportFrom)
DOCUMENTED = (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)
NEGATED = {ast.In: ast.NotIn, ast.Is: ast.IsNot}

FUNCTIONS = (ast.FunctionDef, ast.AsyncFunctionDef, ast.Lambda)

Imported = tuple[str, str]


def bound_by(node: ast.Import | ast.ImportFrom) -> list[Imported]:
    """The names that an import binds, with what each one stands for."""
    if isinstance(node, ast.ImportFrom):
        source = "." * node.level + (node.module or "")
        return [(alias.asname or alias.name, f"{source}:{alias.name}") for alias in node.names]
    return [
        (alias.asname, alias.name) if alias.asname else (alias.name.split(".")[0], alias.name)
        for alias in node.names
    ]


class Rewriter(ast.NodeTransformer):
    """Undoes the rewrites, and takes the imports out."""

    def __init__(self) -> None:
        self.blocks: list[list[Imported]] = []
        self.scopes: list[ast.AST] = []
        self.scope: ast.AST = ast.Module([], [])

    def generic_visit(self, node: ast.AST) -> ast.AST:
        outer = self.scope
        if isinstance(node, DOCUMENTED):
            self.scope = node
        self.take_imports(node)
        super().generic_visit(node)
        self.scope = outer
        return node

    def take_imports(self, node: ast.AST) -> None:
        for field in ("body", "orelse", "finalbody"):
            body = getattr(node, field, None)
            if not isinstance(body, list):
                continue
            kept, run = [], []
            for statement in body:
                if isinstance(statement, IMPORTS):
                    run.extend(bound_by(statement))
                    continue
                if isinstance(statement, ast.Pass):
                    continue
                self.add(run)
                run = []
                kept.append(statement)
            self.add(run)
            setattr(node, field, kept)

    def add(self, run: list[Imported]) -> None:
        self.blocks.append(run)
        self.scopes.append(self.scope)

    def visit_UnaryOp(self, node: ast.UnaryOp) -> ast.AST:
        self.generic_visit(node)
        inner = node.operand
        if isinstance(node.op, ast.Not) and isinstance(inner, ast.Compare) and len(inner.ops) == 1:
            if opposite := NEGATED.get(type(inner.ops[0])):
                return ast.Compare(inner.left, [opposite()], inner.comparators)
        return node

    def visit_JoinedStr(self, node: ast.JoinedStr) -> ast.AST:
        self.generic_visit(node)
        if all(isinstance(value, ast.Constant) for value in node.values):
            return ast.Constant("".join(value.value for value in node.values))
        return node


def comments(source: str) -> Counter:
    tokens = tokenize.generate_tokens(io.StringIO(source).readline)
    return Counter(
        token.string.lstrip("#: ").rstrip() for token in tokens if token.type == tokenize.COMMENT
    )


def docstrings(tree: ast.AST) -> list[str | None]:
    return [ast.get_docstring(node) for node in ast.walk(tree) if isinstance(node, DOCUMENTED)]


def binds(function: ast.AST, name: str) -> bool:
    """Whether a function has a variable of its own by a name."""
    is_own = False
    pending = list(ast.iter_child_nodes(function))
    while pending:
        node = pending.pop()
        if isinstance(node, ast.Global | ast.Nonlocal) and name in node.names:
            return False
        is_own |= isinstance(node, ast.arg) and node.arg == name
        is_own |= isinstance(node, ast.Name) and node.id == name and not is_read(node)
        is_own |= isinstance(node, IMPORTS) and any(bound == name for bound, _ in bound_by(node))
        if not isinstance(node, (*FUNCTIONS, ast.ClassDef)):
            pending.extend(ast.iter_child_nodes(node))
    return is_own


def is_read(node: ast.Name) -> bool:
    return isinstance(node.ctx, ast.Load)


def reads(scope: ast.AST, name: str) -> bool:
    """Whether the code of a scope reads one of its names, also in an inner function or in a
    string that is code, such as a quoted annotation."""
    pending = list(ast.iter_child_nodes(scope))
    while pending:
        node = pending.pop()
        if isinstance(node, ast.Name) and node.id == name and is_read(node):
            return True
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            text = node.value
            is_short = len(text) < 200 and text.isprintable()
            if is_short and name in re.findall(r"\w+", text) and is_code(text):
                return True
        if not (isinstance(node, FUNCTIONS) and binds(node, name)):
            pending.extend(ast.iter_child_nodes(node))
    return False


def is_code(text: str) -> bool:
    try:
        ast.parse(text.strip(), mode="eval")
    except (SyntaxError, ValueError, MemoryError, RecursionError):
        return False
    return True


def last_bindings(block: list[Imported]) -> dict[str, set[str]]:
    """What each name stands for after a block. `import a.b` and `import a.c` both add to `a`."""
    bound: dict[str, set[str]] = {}
    for name, source in block:
        is_submodule = source.split(".")[0] == name and ":" not in source
        if is_submodule and all(kept.split(".")[0] == name for kept in bound.get(name, ())):
            bound.setdefault(name, set()).add(source)
        else:
            bound[name] = {source}
    return bound


def problem_between(before: str, after: str) -> str | None:
    trees = ast.parse(before), ast.parse(after)
    if docstrings(trees[0]) != docstrings(trees[1]):
        return "docstring"
    if comments(before) != comments(after):
        return "comments"
    rewriters = Rewriter(), Rewriter()
    old, new = (
        ast.dump(rewriter.visit(tree)) for rewriter, tree in zip(rewriters, trees, strict=True)
    )
    if old != new:
        return "code"
    old_blocks, new_blocks = (rewriter.blocks for rewriter in rewriters)
    if len(old_blocks) != len(new_blocks):
        return "blocks"
    blocks = zip(old_blocks, new_blocks, rewriters[1].scopes, strict=True)
    for old_block, new_block, scope in blocks:
        old_names, new_names = last_bindings(old_block), last_bindings(new_block)
        for name, sources in old_names.items():
            kept = new_names.pop(name, set())
            if kept != sources and (kept - sources or reads(scope, name)):
                return f"import of {name}"
        if new_names:
            return "new import"
    return None


def undefined(ruff: Path, project: Path) -> Counter:
    select = ["--select", "F821,F822", "--output-format", "json-lines", "."]
    output = guarded([ruff, "check", "--isolated", "--no-cache", "--quiet", *select], project)
    findings = [json.loads(line) for line in (output or "").splitlines()]
    return Counter(
        (finding["filename"].removeprefix(str(project)), finding["message"]) for finding in findings
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--ruff", type=Path, required=True)
    parser.add_argument("--plain", type=Path, required=True)
    parser.add_argument("--xfmt", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    options = parser.parse_args()
    ruff, plain, xfmt = (path.resolve() for path in (options.ruff, options.plain, options.xfmt))
    sys.setrecursionlimit(10_000)
    warnings.simplefilter("ignore", category=SyntaxWarning)
    before = options.work.resolve() / "before"
    after = options.work.resolve() / "after"
    projects = copy_projects(options.corpus, before, SUFFIXES, "pyproject.toml")
    shutil.rmtree(after, ignore_errors=True)
    shutil.copytree(before, after)
    failures = []
    for project in projects:
        fixed = after / project.name
        guarded([plain, "."], project)
        old = undefined(ruff, project)
        guarded([xfmt, "."], fixed)
        new = undefined(ruff, fixed)
        failures.extend(f"undefined: {project.name}{file} {message}" for file, message in new - old)
        texts = {file: (fixed / file).read_bytes() for file in each_file(fixed, SUFFIXES)}
        guarded([xfmt, "."], fixed)
        failures.extend(
            f"unstable: {project.name}/{file}"
            for file, text in texts.items()
            if (fixed / file).read_bytes() != text
        )
    checked = changed = 0
    for file in each_file(before, SUFFIXES):
        try:
            old_text = (before / file).read_text(encoding="utf-8")
            new_text = (after / file).read_text(encoding="utf-8")
            ast.parse(old_text)
        except (SyntaxError, UnicodeDecodeError, ValueError, RecursionError):
            continue
        checked += 1
        changed += old_text != new_text
        try:
            problem = problem_between(old_text, new_text)
        except SyntaxError as error:
            problem = f"no longer parses: {error}"
        if problem:
            failures.append(f"{problem}: {file}")
    print("\n".join(failures))
    print(f"{checked} files checked, {changed} fixed, {len(failures)} problems")
    sys.exit(bool(failures))


if __name__ == "__main__":
    main()
