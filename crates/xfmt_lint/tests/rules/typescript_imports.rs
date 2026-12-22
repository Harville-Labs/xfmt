use crate::{
    fixes::{assert_fixed, assert_kept},
    support::assert_rule,
};

#[test]
fn a_name_that_nobody_uses_is_deleted_while_the_import_stays() {
    assert_fixed(
        "a.ts",
        &[
            (
                "import { a, b } from \"c\";\nuse(a);\n",
                "import { a } from \"c\";\nuse(a);\n",
            ),
            (
                "import a, { b } from \"c\";\nuse(a);\n",
                "import a from \"c\";\nuse(a);\n",
            ),
            (
                "import a, { b } from \"c\";\nuse(b);\n",
                "import { b } from \"c\";\nuse(b);\n",
            ),
            (
                "import a, * as b from \"c\";\nuse(b);\n",
                "import * as b from \"c\";\nuse(b);\n",
            ),
            (
                "import type { A } from \"a\";\nexport const b = 1;\n",
                "export const b = 1;\n",
            ),
        ],
    );
}

#[test]
fn an_import_that_may_do_something_when_it_loads_is_only_reported() {
    for path in ["a.js", "a.ts"] {
        assert_kept(path, &["import a from \"a\";\nexport const b = 1;\n"]);
    }
    assert_kept(
        "a.ts",
        &[
            "import type { A } from \"a\";\n",
            "import { a, b /* why */ } from \"c\";\nuse(a);\n",
            "// eslint-disable-next-line\nimport { a, b } from \"c\";\nuse(a);\n",
            "import a = require(\"a\");\nexport const b = 1;\n",
        ],
    );
    assert_kept(
        "a.tsx",
        &["import { a, h } from \"preact\";\nexport const b = <p>{a}</p>;\n"],
    );
}

#[test]
fn unsorted_imports_are_reported() {
    assert_rule(
        "a.ts",
        "unsorted-imports",
        1,
        "import b from \"b\";\nimport a from \"a\";\nuse(a, b);\n",
        "import a from \"a\";\nimport b from \"b\";\nuse(a, b);\n",
    );
}

#[test]
fn imports_are_sorted_from_far_to_near() {
    let source = "import e from \"./e\";\nimport d from \"../d\";\nimport c from \"@/c\";\nimport { z, type B, a } from \"b\";\nimport fs from \"node:fs\";\nuse(a, B, c, d, e, fs, z);\n";
    let expected = "import fs from \"node:fs\";\nimport { a, type B, z } from \"b\";\nimport c from \"@/c\";\nimport d from \"../d\";\nimport e from \"./e\";\nuse(a, B, c, d, e, fs, z);\n";
    assert_fixed("a.ts", &[(source, expected)]);
}

#[test]
fn imports_of_one_module_become_one() {
    let source = "import { b } from \"m\";\nimport d from \"m\";\nimport { a } from \"m\";\nimport type { T } from \"m\";\nuse(a, b, d);\nlet x: T;\n";
    let expected =
        "import type { T } from \"m\";\nimport d, { a, b } from \"m\";\nuse(a, b, d);\nlet x: T;\n";
    assert_fixed("a.ts", &[(source, expected)]);
}

#[test]
fn no_import_moves_past_one_that_runs_code_or_a_comment_that_stands_alone() {
    assert_kept(
        "a.ts",
        &[
            "import b from \"b\";\nimport \"side\";\nimport a from \"a\";\nuse(a, b);\n",
            "import b from \"b\";\n// Local.\n\nimport a from \"a\";\nuse(a, b);\n",
            "import b from \"b\";\nuse(b);\nimport a from \"a\";\nuse(a);\n",
        ],
    );
}

#[test]
fn comments_move_with_their_import() {
    let source = "// Header.\n\n// about b\nimport b from \"b\"; // beside b\n// about a\nimport { z, y } from \"a\";\nimport {\n  // about d\n  d,\n  c, // beside c\n} from \"c\";\nuse(b, c, d, y, z);\n";
    let expected = "// Header.\n\n// about a\nimport { y, z } from \"a\";\n// about b\nimport b from \"b\"; // beside b\nimport {\nc, // beside c\n// about d\nd,\n} from \"c\";\nuse(b, c, d, y, z);\n";
    assert_fixed("a.ts", &[(source, expected)]);
}

#[test]
fn a_comment_at_the_top_stays_unless_it_is_about_the_next_line() {
    let imports = "import b from \"b\";\nimport a from \"a\";\nuse(a, b);\n";
    let sorted = "import a from \"a\";\nimport b from \"b\";\nuse(a, b);\n";
    assert_fixed(
        "a.ts",
        &[
            (
                &format!("// Header.\n{imports}"),
                &format!("// Header.\n\n{sorted}"),
            ),
            (
                &format!("// Header.\n// @ts-expect-error untyped\n{imports}"),
                "// Header.\n\nimport a from \"a\";\n// @ts-expect-error untyped\nimport b from \"b\";\nuse(a, b);\n",
            ),
        ],
    );
}

#[test]
fn scripts_in_components_are_fixed_in_place() {
    let source = "<script lang=\"ts\">\nimport B from \"./B.svelte\";\nimport { a, c } from \"a\";\n</script>\n\n<B>{c}</B>\n";
    let expected = "<script lang=\"ts\">\nimport { c } from \"a\";\nimport B from \"./B.svelte\";\n</script>\n\n<B>{c}</B>\n";
    assert_fixed("a.svelte", &[(source, expected)]);
}
