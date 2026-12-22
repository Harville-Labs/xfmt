use crate::support::assert_rule;

#[test]
fn bool_comparison() {
    assert_rule(
        "a.rs",
        "bool-comparison",
        2,
        "fn f() {\n    if a == true { g(); }\n}\n",
        "fn f() {\n    if a == b { g(); }\n    if a == true as Boolean { g(); }\n}\n",
    );
}

#[test]
fn filter_next() {
    assert_rule(
        "a.rs",
        "filter-next",
        2,
        "fn f() {\n    a.filter(|b| c(b)).next()\n}\n",
        "fn f() {\n    a.filter(|b| c(b)).next_back()\n}\n",
    );
}

#[test]
fn nth_zero() {
    assert_rule(
        "a.rs",
        "nth-zero",
        2,
        "fn f() {\n    a.nth(0)\n}\n",
        "fn f() {\n    a.nth(1)\n}\n",
    );
}

#[test]
fn empty_format() {
    assert_rule(
        "a.rs",
        "empty-format",
        2,
        "fn f() {\n    g(format!(\"a\"));\n}\n",
        "fn f() {\n    g(format!(\"{a}\"));\n    g(format!(\"a{{\"));\n    g(format!(\"a\", b));\n}\n",
    );
}

#[test]
fn needless_return_ignores_early_exits_and_macros() {
    assert_rule(
        "a.rs",
        "needless-return",
        2,
        "fn f() -> u8 {\n    return 1;\n}\n",
        "fn f() -> u8 {\n    if a { return 1; }\n    2\n}\nfn g() {\n    if h.peek(Token![fn]) { return 1; }\n}\n",
    );
    assert_rule(
        "a.rs",
        "needless-return",
        3,
        "fn f() -> A {\n    g();\n    return A { b: 1 };\n}\n",
        "fn f() {\n    return;\n}\n",
    );
}

#[test]
fn repeated_field_needs_a_struct_value() {
    assert_rule(
        "a.rs",
        "repeated-field",
        2,
        "fn f() {\n    A { b: b }\n}\n",
        "struct A { b: b }\nfn f() {\n    A { b: c, d }\n}\ndefine! { a: a }\nmacro_rules! m { ($a:ident) => { B { $a: $a } } }\n",
    );
}

#[test]
fn unbounded_write() {
    assert_rule(
        "a.c",
        "unbounded-write",
        2,
        "void f(void) {\n  strcpy(a, b);\n}\n",
        "char *strcpy(char *a, const char *b);\nvoid f(void) {\n  a.strcpy(b);\n  fmt::sprintf(\"a\");\n  vsprintf(a, b);\n  snprintf(a, 1, \"b\");\n}\n",
    );
}

#[test]
fn memset_length() {
    assert_rule(
        "a.c",
        "memset-length",
        2,
        "void f(void) {\n  memset(a, sizeof a, 0);\n}\n",
        "void f(void) {\n  memset(a, 0, sizeof a);\n  memset(a, 0, 0);\n}\n",
    );
}

#[test]
fn catch_by_value() {
    assert_rule(
        "a.cpp",
        "catch-by-value",
        2,
        "void f() {\n  try { g(); } catch (std::runtime_error e) { h(e); }\n}\n",
        "void f() {\n  try { g(); } catch (const std::runtime_error& e) { h(e); }\n}\n",
    );
}

#[test]
fn header_namespace() {
    assert_rule(
        "a.hpp",
        "header-namespace",
        2,
        "#pragma once\nusing namespace std;\n",
        "#pragma once\nusing std::string;\ninline void f() {\n  using namespace std;\n}\n",
    );
}

#[test]
fn include_guard() {
    assert_rule(
        "a.h",
        "include-guard",
        1,
        "#include <b.h>\nstruct a {\n  int b;\n};\n",
        "#ifndef A_H\n#define A_H\nstruct a {\n  int b;\n};\n#endif\n",
    );
    assert_rule(
        "a.hpp",
        "include-guard",
        1,
        "class a {\n  int b;\n};\n",
        "#pragma once\nclass a {\n  int b;\n};\n",
    );
    assert_rule(
        "b.h",
        "include-guard",
        1,
        "enum a { b };\n",
        "#import \"a.h\"\nenum a { b };\n",
    );
}
