use crate::{
    fixes::{assert_fixed, assert_kept, fixed},
    support::{assert_rule, findings},
};

#[test]
fn an_unused_import_is_deleted() {
    assert_fixed(
        "a.py",
        &[
            ("import a\nimport b\n\nb()\n", "import b\n\nb()\n"),
            ("from a import b, c\n\nc()\n", "from a import c\n\nc()\n"),
            ("from a import b, c\n\nb()\n", "from a import b\n\nb()\n"),
            (
                "from a import (\n    b,\n    c,\n)\n\nb()\n",
                "from a import (\n    b,\n)\n\nb()\n",
            ),
            (
                "from a import b as c, d\n\nd()\n",
                "from a import d\n\nd()\n",
            ),
            ("import a; import b\n\nb()\n", "import b\n\nb()\n"),
            ("import b; import a\n\nb()\n", "import b\n\nb()\n"),
            ("import a;\nb = 1\n", "b = 1\n"),
        ],
    );
}

#[test]
fn a_block_without_its_imports_still_has_a_body() {
    assert_fixed(
        "a.py",
        &[
            (
                "if TYPE_CHECKING:\n    import a\n    import b\nTYPE_CHECKING = 1\n",
                "if TYPE_CHECKING:\n    pass\nTYPE_CHECKING = 1\n",
            ),
            ("def f():\n    import a\n", "def f():\n    pass\n"),
            ("def f(): import a\n", "def f(): pass\n"),
            (
                "def f():\n    import a\n\n    return 1\n",
                "def f():\n\n    return 1\n",
            ),
        ],
    );
}

#[test]
fn an_import_that_may_still_have_a_use_is_only_reported() {
    let sources = [
        "import a  # why\n",
        "x = 1\n# why\nimport a\n",
        "import a  # noqa\n",
        "# ruff: noqa: F401\nimport a\n",
        "# fmt: off\nimport a\n# fmt: on\n",
        "import a\n\neval(\"a\")\n",
        "import a\n\nglobals()[b]()\n",
        "from fixtures import a\n\n\ndef test_b(a):\n    return a\n",
        "def f():\n    \"\"\"Adds.\n\n    >>> a.b()\n    \"\"\"\n\n\nimport a\n",
        "import a\n\nx = 1  # type: a.B\n",
        "def f():\n    import a\n    \"not a docstring\"\n",
        "with a():\n    import b\na = 1\n",
        "if a:\n    from b import c\nelse:\n    from d import c  # noqa\na = 1\n",
    ];
    for source in sources {
        let is_reported = findings("a.py", source)
            .iter()
            .any(|finding| finding.rule.name() == "unused-import");
        assert!(is_reported, "{source}");
        assert_eq!(fixed("a.py", source), source);
    }
    assert_kept("conftest.py", &["from fixtures import a\n"]);
}

#[test]
fn unsorted_imports_are_reported() {
    assert_rule(
        "a.py",
        "unsorted-imports",
        1,
        "import b\nimport a\n\na(b)\n",
        "import a\nimport b\n\na(b)\n",
    );
}

#[test]
fn imports_are_grouped_and_sorted() {
    let source = "from . import e\nimport third\nimport os, sys\nfrom a import c, B, D10, D9, A_B, d as x\nfrom __future__ import annotations\nfrom a import b\nfrom .. import f\nimport a.b\nuse(e, third, os, sys, c, B, D10, D9, A_B, x, b, f, a)\n";
    let expected = "from __future__ import annotations\n\nimport os\nimport sys\n\nimport a.b\nimport third\nfrom a import A_B, D9, D10, B, b, c\nfrom a import d as x\n\nfrom .. import f\nfrom . import e\nuse(e, third, os, sys, c, B, D10, D9, A_B, x, b, f, a)\n";
    assert_fixed("a.py", &[(source, expected)]);
}

#[test]
fn comments_move_with_their_import() {
    let source = "# Header.\nimport b  # about b\n# about a\nimport a\nfrom d import (  # about d\n    z,\n    # above y\n    y,  # beside y\n)\nuse(a, b, z, y)\n";
    let expected = "# Header.\n\n# about a\nimport a\nimport b  # about b\nfrom d import (  # about d\n    # above y\n    y,  # beside y\n    z,\n)\nuse(a, b, z, y)\n";
    assert_fixed("a.py", &[(source, expected)]);
}

#[test]
fn imports_whose_order_may_matter_are_not_sorted() {
    assert_kept(
        "a.py",
        &[
            "from b import *\nimport a\n\na()\n",
            "import b\n\nb()\nimport a\n\na()\n",
            "import b  # isort: skip\nimport a\n\na(b)\n",
            "import b  # noqa: I001\nimport a\n\na(b)\n",
            "# fmt: off\nimport b\nimport a\n# fmt: on\na(b)\n",
        ],
    );
    let conflict = "from b import x\nfrom a import x\n\nx()\n";
    assert_kept("a.py", &[conflict]);
    let messages = findings("a.py", conflict);
    assert!(
        messages
            .iter()
            .any(|finding| finding.message.contains("imported twice"))
    );
}
