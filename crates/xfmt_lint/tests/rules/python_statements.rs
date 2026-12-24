use crate::support::{assert_only, assert_rule, lint};

fn rule(name: &'static str, line: usize, broken: &str, fine: &str) {
    assert_rule("a.py", name, line, broken, fine);
}

#[test]
fn star_import() {
    rule(
        "star-import",
        1,
        "from a import *\n",
        "from a import (b)\n\nb(*[1])\n",
    );
}

#[test]
fn mutable_default() {
    rule(
        "mutable-default",
        1,
        "def f(x=[]):\n    return x\n",
        "def f(x=(), y=None, z=[1][0]):\n    return x, y, z\n",
    );
    rule(
        "mutable-default",
        1,
        "def f(x: dict = dict()):\n    return x\n",
        "from typing import Sequence\n\n\ndef f(x: Sequence[int] = []):\n    return x\n",
    );
}

#[test]
fn singleton_comparison() {
    rule(
        "singleton-comparison",
        2,
        "x = 1\ny = x == None\n",
        "x = 1\ny = x is None\nz = 1 == True\n",
    );
    rule(
        "singleton-comparison",
        2,
        "x = 1\ny = False != x\n",
        "x = 1\ny = x == True & x\n",
    );
}

#[test]
fn literal_identity() {
    rule(
        "literal-identity",
        2,
        "x = 1\ny = x is \"a\"\n",
        "x = 1\ny = x is None or x is not Ellipsis\n",
    );
    rule(
        "literal-identity",
        2,
        "x = 1\ny = x is not []\n",
        "x = 1\ny = x is [x][0]\n",
    );
}

#[test]
fn nan_comparison() {
    rule(
        "nan-comparison",
        3,
        "import math\n\nx = 1 == math.nan\n",
        "import math\n\nx = 1 == math.pi\n",
    );
}

#[test]
fn negated_operator() {
    rule(
        "negated-operator",
        2,
        "x = [1]\ny = not 1 in x\n",
        "x = [1]\ny = 1 not in x\n",
    );
    rule(
        "negated-operator",
        2,
        "x = [1]\ny = not (x is None)\n",
        "x = [1]\ny = not (x is None or 1 in x)\n",
    );
}

#[test]
fn empty_f_string() {
    rule(
        "empty-f-string",
        1,
        "x = f\"a {{b}}\"\n",
        "x = 1\ny = f\"a\" f\"{x}\"\n",
    );
}

#[test]
fn tuple_condition() {
    assert_only(
        "a.py",
        "tuple-condition",
        2,
        "x = 1\nassert (x, \"message\")\n",
        "x = 1\nassert (x), \"message\"\nassert (max(x, 2))\n",
    );
    rule(
        "tuple-condition",
        2,
        "x = 1\nif (x, 2):\n    x = 2\n",
        "x = 1\nif (x, 2) == (1, 2):\n    x = 2\n",
    );
}

#[test]
fn duplicate_key() {
    rule(
        "duplicate-key",
        1,
        "x = {\"a\": 1, 'a': 2}\n",
        "x = {\"a\": 1, b\"a\": 2, \"b\": {\"a\": 1}}\n",
    );
    rule(
        "duplicate-key",
        1,
        "x = {1, 2, 1}\n",
        "x = {1.5, 1.25}\ny = [1, 1]\n",
    );
}

#[test]
fn unreachable() {
    rule(
        "unreachable",
        3,
        "def f():\n    return 1\n    print(2)\n",
        "def f(x):\n    if x: return 1\n    print(2)\n",
    );
    rule(
        "unreachable",
        3,
        "for x in range(3):\n    continue\n    print(x)\n",
        "def f():\n    return\n    yield\n",
    );
}

#[test]
fn finally_exit() {
    rule(
        "finally-exit",
        5,
        "def f(g):\n    try:\n        g()\n    finally:\n        return 1\n",
        "def f(g):\n    try:\n        g()\n    finally:\n        for x in range(3):\n            break\n",
    );
}

#[test]
fn raise_not_implemented() {
    rule(
        "raise-not-implemented",
        2,
        "def f():\n    raise NotImplemented\n",
        "def f():\n    return NotImplemented\n",
    );
}

#[test]
fn self_assignment() {
    rule(
        "self-assignment",
        2,
        "x = 1\nx = x\n",
        "x = 1\n\n\nclass A:\n    x = x\n",
    );
}

#[test]
fn useless_expression() {
    rule(
        "useless-expression",
        2,
        "x = 1\nx == 2\n",
        "x = 1\nx = 1 == 2\n",
    );
    rule(
        "useless-expression",
        2,
        "x = 1\nx.real\n",
        "x = {}\ntry:\n    x.real\nexcept AttributeError:\n    x = 1\n...\n",
    );
}

#[test]
fn blocking_sleep() {
    rule(
        "blocking-sleep",
        5,
        "import time\n\n\nasync def f():\n    time.sleep(1)\n",
        "import time\n\n\nasync def f():\n    def g():\n        time.sleep(1)\n\n    return g\n",
    );
}

#[test]
fn dangling_task() {
    rule(
        "dangling-task",
        5,
        "import asyncio\n\n\nasync def f(g):\n    asyncio.create_task(g())\n",
        "import asyncio\n\n\nasync def f(g):\n    await asyncio.create_task(g())\n",
    );
}

#[test]
fn naive_utc() {
    rule(
        "naive-utc",
        3,
        "import datetime\n\nx = datetime.datetime.utcnow()\n",
        "import clock\n\nx = clock.Timestamp.utcnow()\n",
    );
}

#[test]
fn broad_raises() {
    rule(
        "broad-raises",
        5,
        "import pytest\n\n\ndef test_a(f):\n    with pytest.raises(Exception):\n        f()\n",
        "import pytest\n\n\ndef test_a(f):\n    with pytest.raises(Exception, match=\"a\"):\n        f()\n",
    );
}

#[test]
fn nesting_counts_blocks_and_restarts_in_functions() {
    let deep = "for x in []:\n if x:\n  for x in []:\n   with x:\n    while x:\n     x = 1\n";
    assert_eq!(lint("a.py", deep), [("nesting", 5)]);
    let function =
        "for x in []:\n if x:\n  if x:\n   def f(x):\n    if x:\n     while x:\n      x = 1\n";
    assert_eq!(lint("a.py", function), []);
}

#[test]
fn unbalanced_code_reports_only_what_does_not_need_parsing() {
    assert_eq!(lint("a.py", "import os\nx = (1,\ny == None\n"), []);
    assert_eq!(lint("a.py", "import os\nx = 1)\n"), []);
}
