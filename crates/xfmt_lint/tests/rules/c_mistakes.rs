use crate::support::{assert_fires, assert_rule, assert_silent, lint};

#[test]
fn a_case_that_runs_into_the_next() {
    assert_rule(
        "a.c",
        "fallthrough",
        5,
        "void f(int a) {\n    switch (a) {\n    case 1:\n        b();\n    case 2:\n        c();\n    }\n}\n",
        "void f(int a) {\n    switch (a) {\n    case 1:\n    case 2:\n        b();\n        break;\n    default:\n        c();\n    }\n}\n",
    );
    let switch =
        |body: &str| format!("int f(int a) {{ switch (a) {{ case 1: {body} case 2: c(); }} }}\n");
    for body in [
        "b = 1;",
        "{ b(); }",
        "if (b) { c(); }",
        "b++;",
        "(void)b();",
    ] {
        assert_fires("a.cpp", "fallthrough", &[&switch(body)]);
    }
    for body in [
        "return b;",
        "goto b;",
        "{ b(); break; }",
        "b(); // falls through\n",
        "b(); /* FALLTHRU */",
        "b(); [[fallthrough]];",
        "b(); __attribute__((fallthrough));",
        "b(); FALLTHROUGH;",
        "abort();",
        "std::exit(1);",
        "b(); FAIL();",
        "if (b) { return 1; } else { return 2; }",
        "for (;;) { b(); }",
        "b();\n#if C\nbreak;\n#endif\n",
    ] {
        assert_silent("a.cpp", "fallthrough", &[&switch(body)]);
    }
}

#[test]
fn a_macro_that_operators_can_split() {
    assert_fires(
        "a.c",
        "macro-parentheses",
        &[
            "#define A(b) (b * 2)\n",
            "#define A(b, c) ((b) + c)\n",
            "#define A(b) (1 << b)\n",
            "#define A 1 + 2\n",
            "#define A B | C\n",
            "#define A(b) (b) + 1\n",
        ],
    );
    assert_silent(
        "a.c",
        "macro-parentheses",
        &[
            "#define A(b) ((b) * 2)\n",
            "#define A (1 + 2)\n",
            "#define A -1\n",
            "#define A(b) f(b, 1)\n",
            "#define A(b) b##_c + 1;\n",
            "#define A(b) (c.b + 1)\n",
            "#define A(b) (c->b + 1)\n",
            "#define A(b) ((void *)&b)\n",
            "#define A(b) b * c;\n",
            "#define A (b) + 1;\n",
            "#define A const char *\n",
            "#define A\n",
        ],
    );
}

#[test]
fn a_realloc_that_can_lose_the_memory() {
    assert_fires(
        "a.c",
        "lost-realloc",
        &[
            "void f() { a = realloc(a, 2); }\n",
            "void f() { a->b = (char *)realloc(a->b, c); }\n",
        ],
    );
    assert_silent(
        "a.c",
        "lost-realloc",
        &[
            "void f() { b = realloc(a, 2); }\n",
            "void f() { char *a = realloc(b->a, 2); }\n",
            "void f() { b->a = realloc(a, 2); }\n",
        ],
    );
}

#[test]
fn a_header_that_is_included_twice() {
    assert_rule(
        "a.c",
        "duplicate-include",
        3,
        "#include \"a.h\"\n#include <b.h>\n#include \"a.h\"\n",
        "#include \"a.h\"\n#include <a.h>\n#include \"b.h\"\n",
    );
    assert_silent(
        "a.c",
        "duplicate-include",
        &[
            "#define A 1\n#include \"a.h\"\n#undef A\n#define A 2\n#include \"a.h\"\n",
            "#if A\n#include \"a.h\"\n#else\n#include \"a.h\"\n#endif\n",
            "#include \"a.inc\"\n#include \"a.inc\"\n",
            "#include A\n#include A\n",
        ],
    );
}

#[test]
fn a_scanf_without_a_width() {
    assert_fires(
        "a.c",
        "unbounded-write",
        &[
            "void f() { scanf(\"%s\", a); }\n",
            "void f() { fscanf(b, \"%d %s\", c, a); }\n",
        ],
    );
    assert_silent(
        "a.c",
        "unbounded-write",
        &["void f() { scanf(\"%63s %d\", a, b); }\n"],
    );
}

#[test]
fn mistakes_that_rust_shares_with_c() {
    for path in ["a.c", "a.cpp"] {
        assert_fires(
            path,
            "identical-branches",
            &["void f() { if (a) { b(); } else { b(); } }\n"],
        );
        assert_silent(
            path,
            "identical-branches",
            &["void f() { if (a) {\n#if C\nb();\n#endif\n} else {\n#if D\nb();\n#endif\n} }\n"],
        );
        assert_fires(
            path,
            "duplicate-case",
            &["void f() { if (a == 1) { b(); } else if (a == 1) { c(); } }\n"],
        );
        assert_fires(
            path,
            "same-operands",
            &["void f() { if (a->b == a->b) { c(); } }\n"],
        );
        assert_fires(
            path,
            "single-iteration",
            &["int f() { for (int i = 0; i < a; i++) { b(); return i; } }\n"],
        );
        assert_silent(
            path,
            "single-iteration",
            &[
                "void f() { while (1) { b(); break; } }\n",
                "void f() { do { b(); break; } while (0); }\n",
            ],
        );
    }
}

#[test]
fn every_prefix_of_a_c_file_is_read_without_failing() {
    let source = "#include \"a.h\"\n#if B\n#define C(d, e) d + (e) * 2 \\\n + #d ## e\n#else\n#undef C\n#endif\nvoid f() { switch (a) { case B::c: b(); [[fallthrough]]; case 2: { a[1] = realloc(a[1], 2); } default: std::d(); } while (a) { scanf(\"%s\", a); break; } if (a->b != a->b) { c; } else if (a) { c; } else { c; } }\n";
    for end in 0..source.len() {
        for path in ["a.c", "a.hpp"] {
            lint(path, &source[..end]);
            lint(path, &source[end..]);
        }
    }
}
