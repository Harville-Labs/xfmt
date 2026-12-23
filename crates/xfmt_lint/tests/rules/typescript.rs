use crate::support::assert_rule;

#[test]
fn loose_equality_allows_null() {
    assert_rule(
        "a.ts",
        "loose-equality",
        1,
        "export const a = b == c;\n",
        "export const a = b == null || b === c || undefined != c;\n",
    );
}

#[test]
fn jsx_text_is_not_code() {
    assert_rule(
        "a.tsx",
        "var",
        1,
        "export var a = <p>b</p>;\n",
        "export function A() {\n  return <p>Set the env var names &gt;b</p>;\n}\n",
    );
}

#[test]
fn var_is_allowed_in_ambient_code() {
    assert_rule(
        "a.ts",
        "var",
        1,
        "var a = 1;\n",
        "declare var a: number;\na.var = { var: 1 };\ndeclare global {\n  var b: string;\n}\n",
    );
}

#[test]
fn prefer_const_needs_a_value_and_no_later_write() {
    assert_rule(
        "a.ts",
        "prefer-const",
        1,
        "let a = 1;\nf(a);\n",
        "let a = 1;\na += 1;\nlet b;\nb = 2;\nlet c = 1;\n[c] = d;\nlet e = 1;\ne >>>= 1;\nlet g = 1;\n({ g } = d);\nexport let h = 1;\nf(a, b, c, e, g);\n",
    );
    assert_rule(
        "a.ts",
        "prefer-const",
        2,
        "const x = 1;\nlet a = { x };\nf(a.x);\n",
        "let a = 1;\nfor (a of b) f(a);\nlet c = 1;\n(c as B) = 2;\n",
    );
}

#[test]
fn assignment_in_condition_allows_double_parentheses() {
    assert_rule(
        "a.ts",
        "assignment-in-condition",
        1,
        "if (a = b) f();\n",
        "if ((a = b)) f();\nwhile (a == null) f();\nif (a = 1, b) f();\n",
    );
    assert_rule(
        "a.c",
        "assignment-in-condition",
        2,
        "void f(void) {\n  while (p = next()) g();\n}\n",
        "void f(void) {\n  while ((p = next())) g();\n}\n",
    );
    assert_rule(
        "a.cpp",
        "assignment-in-condition",
        2,
        "void f() {\n  if (a->b[1] = c) g();\n}\n",
        "void f() {\n  if (auto [a, b] = c(); b) g();\n  if (int d = c()) g();\n}\n",
    );
}

#[test]
fn empty_block_allows_a_comment_and_an_empty_function() {
    assert_rule(
        "a.ts",
        "empty-block",
        1,
        "if (a) {\n} else {\n  f();\n}\n",
        "const f = () => {};\nif (a) f();\nif (b) ;\nelse f();\n",
    );
    assert_rule(
        "a.c",
        "empty-block",
        2,
        "void f(void) {\n  if (a); {\n    g();\n  }\n}\n",
        "void f(void) {\n  while (a) {\n  }\n}\n",
    );
}

#[test]
fn duplicate_case_compares_one_switch() {
    assert_rule(
        "a.ts",
        "duplicate-case",
        3,
        "switch (a) {\n  case \"b\": f(); break;\n  case \"b\": g();\n}\n",
        "switch (a) {\n  case \"b\": switch (c) { case \"b\": f(); }\n  case \"c\": f(); break;\n  default: g();\n}\n",
    );
    assert_rule(
        "a.c",
        "duplicate-case",
        4,
        "void f(void) {\n  switch (a) {\n    case B: g(); break;\n    case B: h();\n  }\n}\n",
        "void f(void) {\n  switch (a) {\n#if X\n    case B: g(); break;\n#else\n    case B: h();\n#endif\n  }\n}\n",
    );
}

#[test]
fn collapsible_if_needs_nothing_else_in_the_block() {
    assert_rule(
        "a.ts",
        "collapsible-if",
        2,
        "if (a) {\n  if (b) {\n    f();\n  }\n}\n",
        "if (a) {\n  if (b) {\n    f();\n  }\n  g();\n}\nif (a) {\n  if (b) {\n    f();\n  } else {\n    g();\n  }\n}\n",
    );
    assert_rule(
        "a.ts",
        "collapsible-if",
        4,
        "if (a) {\n  f();\n} else {\n  if (b) {\n    g();\n  }\n}\n",
        "if (a) {\n  f();\n} else {\n  if (b) {\n    g();\n  }\n  h();\n}\n",
    );
    assert_rule(
        "a.rs",
        "collapsible-if",
        2,
        "fn f() {\n    if a { if b { g(); } }\n}\n",
        "fn f() {\n    if a { if let Some(b) = c { g(); } }\n    let Some(a) = b else { if c { return; } panic() };\n    let Some(a) = b else { if c { g() } else { h() } };\n}\n",
    );
}

#[test]
fn needless_bool_allows_types() {
    assert_rule(
        "a.ts",
        "needless-bool",
        1,
        "export const a = b > c ? true : false;\n",
        "export type A<T> = T extends string ? true : false;\nexport const a = b ? true : c;\n",
    );
    assert_rule(
        "a.rs",
        "needless-bool",
        2,
        "fn f() -> bool {\n    if a > b { true } else { false }\n}\n",
        "fn f() -> bool {\n    if a > b { true } else { c }\n}\n",
    );
    assert_rule(
        "a.c",
        "needless-bool",
        1,
        "int a = b > c ? true : false;\n",
        "int a = b > c ? 1 : 2;\n",
    );
}

#[test]
fn unknown_type() {
    assert_rule(
        "a.ts",
        "unknown-type",
        1,
        "if (typeof a.b === \"strng\") f();\n",
        "if (typeof a.b === \"string\") f();\nif (a === \"strng\") f();\n",
    );
}

#[test]
fn nan_comparison() {
    assert_rule(
        "a.ts",
        "nan-comparison",
        1,
        "if (a === NaN) f();\n",
        "if (Number.isNaN(a)) f();\n",
    );
}

#[test]
fn async_executor() {
    assert_rule(
        "a.ts",
        "async-executor",
        1,
        "export const a = new Promise(async (b) => b(await c()));\n",
        "export const a = new Promise((b) => b(c()));\n",
    );
}

#[test]
fn unreachable() {
    assert_rule(
        "a.ts",
        "unreachable",
        3,
        "function f() {\n  return 1;\n  g();\n}\n",
        "function f() {\n  return h();\n  function h() {}\n}\n",
    );
    assert_rule(
        "a.ts",
        "unreachable",
        3,
        "function f() {\n  return\n  g();\n}\n",
        "interface A {\n  return(a: string): void;\n  goto(a: string): void;\n  throw?: string;\n  b: string;\n}\n",
    );
    assert_rule(
        "a.ts",
        "unreachable",
        3,
        "function f() {\n  throw a;\n  g();\n}\n",
        "switch (a) {\n  case 1:\n    break\n  case 2:\n    f();\n}\n",
    );
    assert_rule(
        "a.c",
        "unreachable",
        3,
        "int f(void) {\n  return 1;\n  g();\n}\n",
        "int f(void) {\n  if (a) goto end;\n  return 1;\nend:\n  return 2;\n  END_WARNINGS\n}\n",
    );
}

#[test]
fn unused_import_reads_types_templates_and_docs() {
    assert_rule(
        "a.ts",
        "unused-import",
        1,
        "import { a, b } from \"c\";\nb();\n",
        "import a, { type b, c as d, e } from \"f\";\nimport * as g from \"h\";\nimport i = require(\"j\");\nexport { a };\nexport type K = b;\nf(`${d}`, { e }, g.a, ...i);\nimport \"l\";\n",
    );
    assert_rule(
        "a.ts",
        "unused-import",
        1,
        "import { c as a } from \"c\";\nf(d.a, c);\n",
        "import { a } from \"b\";\n/** @type {a} */\nexport const c = 1;\n",
    );
    assert_rule(
        "a.tsx",
        "unused-import",
        1,
        "import { A } from \"a\";\nexport const b = 1;\n",
        "import { A } from \"a\";\nimport React from \"react\";\nexport const b = <A />;\n",
    );
}
