use crate::support::{assert_rule, lint};

fn rule(name: &'static str, line: usize, broken: &str, fine: &str) {
    assert_rule("a.py", name, line, broken, fine);
}

#[test]
fn an_import_nobody_uses_is_reported() {
    rule(
        "unused-import",
        1,
        "import os\n",
        "import os\n\nos.getcwd()\n",
    );
    rule(
        "unused-import",
        1,
        "from a import b as c\n\nb = 1\n",
        "from a import b as b\n",
    );
    rule(
        "unused-import",
        2,
        "def f():\n    import json\n",
        "def f():\n    import json\n\n    return lambda: json\n",
    );
}

#[test]
fn an_import_used_only_in_text_counts_as_used() {
    for source in [
        "import a\n\nprint(f\"{a.b!r:>{a.width}}\")\n",
        "import a\n\n\ndef f(x: \"a.B | None\") -> None:\n    return x\n",
        "from a import B\n\n__all__ = [\"B\"]\n",
        "from typing import TypeAlias\n\nfrom a import B\n\nC: TypeAlias = \"list[B]\"\n",
        "from typing import cast\n\nfrom a import B\n\nx = cast(\"B\", 1)\n",
    ] {
        assert_eq!(lint("a.py", source), [], "{source}");
    }
}

#[test]
fn an_import_with_a_purpose_beyond_its_name_is_left_alone() {
    let guarded = "try:\n    import fast\nexcept ImportError:\n    HAS_FAST = False\n";
    assert_eq!(lint("a.py", guarded), []);
    let submodule = "import a as b\nimport a.c\n\nb.c.d()\n";
    assert_eq!(lint("a.py", submodule), []);
    assert_eq!(lint("package/__init__.py", "from .a import b\n"), []);
    assert_eq!(lint("a.py", "from __future__ import annotations\n"), []);
}

#[test]
fn an_import_shadowed_inside_a_class_is_still_used_by_methods_and_defaults() {
    let method =
        "from a import refine\n\n\nclass C:\n    def refine(self):\n        return refine(self)\n";
    assert_eq!(lint("a.py", method), []);
    let earlier = "from a import Header\n\n\nclass C:\n    header = Typed(Header)\n    Header = 1\n\n\nTyped = 1\n";
    assert_eq!(lint("a.py", earlier), []);
}

#[test]
fn a_local_variable_nobody_reads_is_reported() {
    rule(
        "unused-variable",
        2,
        "def f():\n    x = 1\n",
        "def f():\n    x = 1\n    return x\n",
    );
    rule(
        "unused-variable",
        2,
        "def f(p):\n    with open(p) as file:\n        return 1\n",
        "def f(p):\n    with open(p) as file:\n        return file.read()\n",
    );
    rule(
        "unused-variable",
        4,
        "def f(g):\n    try:\n        g()\n    except ValueError as error:\n        return 1\n",
        "def f(g):\n    try:\n        g()\n    except ValueError as error:\n        return error\n",
    );
    rule(
        "unused-variable",
        2,
        "def f():\n    x: int\n",
        "def f():\n    _x = 1\n    a, b = divmod(5, 2)\n    return a\n",
    );
}

#[test]
fn a_variable_read_somewhere_unusual_is_used() {
    for body in [
        "    x = 1\n\n    def g():\n        return x\n\n    return g",
        "    x = 1\n\n    def g():\n        nonlocal x\n        x = 2\n\n    return g",
        "    x = 1\n    return locals()",
        "    x = 1\n    return {k: v for k, v in locals().items()}",
        "    x = 0\n    x += 1",
        "    global x\n    x = 1",
        "    return [y for y in range(3) if (x := y) and x]",
    ] {
        let source = format!("def f():\n{body}\n");
        assert_eq!(lint("a.py", &source), [], "{source}");
    }
    assert_eq!(lint("a.py", "x = 1\n"), []);
}

#[test]
fn a_name_nobody_defines_is_reported() {
    rule(
        "undefined-name",
        2,
        "def f(count):\n    return cuont\n",
        "def f():\n    return later()\n\n\ndef later():\n    return 1\n",
    );
    rule(
        "undefined-name",
        1,
        "x = [y for z in range(3)]\n",
        "x = [y for y in range(3) for _ in range(y)]\n",
    );
    rule(
        "undefined-name",
        1,
        "x = f\"{y}\"\n",
        "x = f\"{{y}} {1:{2}}\"\n",
    );
    rule(
        "undefined-name",
        1,
        "def f(x: \"Missing\"): return x\n",
        "def f(x: Tensor[int, \"batch time\"]): return x\n\n\nTensor = {}\n",
    );
}

#[test]
fn names_that_could_come_from_elsewhere_are_not_reported() {
    for source in [
        "exec(\"x = 1\")\nprint(x)\n",
        "globals()[\"x\"] = 1\nprint(x)\n",
        "try:\n    text = unicode\nexcept NameError:\n    text = str\n",
        "def f():\n    global x\n    x = 1\n\n\ndef g():\n    return x\n",
        "match [1]:\n    case [a, *rest]:\n        print(a, rest)\n    case {\"k\": v, **more} if v:\n        print(v, more)\n",
        "def f[T](x: T) -> T:\n    return x\n",
        "type Pair[T] = tuple[T, T]\n",
        "x = lambda a, *b, c=1, **d: (a, b, c, d)\n",
        "class A:\n    B = 1\n    C = [B for _ in range(3)]\n",
        "x = {k: ... for k, (v, _) in enumerate([(1, 2)]) if v}\n",
        "total = [1. for v in range(3) if v]\n",
        "print \"python 2\", undefined\n",
    ] {
        assert_eq!(lint("a.py", source), [], "{source}");
    }
    let star = "from a import *\n\nprint(x)\n";
    assert_eq!(lint("a.py", star), [("star-import", 1)]);
}

#[test]
fn an_export_nobody_defines_is_reported() {
    rule(
        "undefined-export",
        1,
        "__all__ = [\"missing\"]\n",
        "__all__ = [\"here\"]\n\n\ndef here():\n    return 1\n",
    );
    let computed = "from a import names\n\n__all__ = [\"missing\"] + names\n";
    assert_eq!(lint("a.py", computed), []);
}

#[test]
fn a_definition_replaced_before_use_is_reported() {
    rule(
        "redefinition",
        5,
        "class T:\n    def test_a(self):\n        return 1\n\n    def test_a(self):\n        return 2\n",
        "class T:\n    @property\n    def a(self):\n        return 1\n\n    @a.setter\n    def a(self, value):\n        return 2\n",
    );
    for source in [
        "import sys\n\nif sys:\n    def f():\n        return 1\nelse:\n    def f():\n        return 2\n",
        "from typing import overload\n\n\n@overload\ndef f(a: int) -> int: ...\n@overload\ndef f(a: str) -> str: ...\ndef f(a):\n    return a\n",
        "import a.b\nimport a.c\n\nprint(a)\n",
    ] {
        assert_eq!(lint("a.py", source), [], "{source}");
    }
}
