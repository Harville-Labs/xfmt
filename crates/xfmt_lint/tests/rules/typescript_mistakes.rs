use crate::support::{assert_fires, assert_silent, lint};

fn check(rule: &str, broken: &[&str], fine: &[&str]) {
    assert_fires("a.ts", rule, broken);
    assert_silent("a.ts", rule, fine);
}

#[test]
fn same_operands() {
    check(
        "same-operands",
        &[
            "if (a && a) {\n  b();\n}\n",
            "const x = c || a.b[0] || a.b[0];\n",
            "return a.b === c.b && a.d === a.d;\n",
        ],
        &[
            "const x = a() && a();\n",
            "const x = a !== a;\n",
            "const x = a.b !== a.b;\n",
            "const x = a && a.b;\n",
            "const x = !a && a;\n",
            "const x = a++ || a++;\n",
            "const x = b === a && a;\n",
            "const x = (a = b) || (a = b);\n",
        ],
    );
    assert_silent("a.test.ts", "same-operands", &["f(a.b === a.b);\n"]);
}

#[test]
fn duplicate_condition() {
    check(
        "duplicate-case",
        &["if (a) {\n  b();\n} else if (c) {\n  d();\n} else if (a) {\n  e();\n}\n"],
        &[
            "if (a) {\n  b();\n}\nif (a) {\n  c();\n}\n",
            "if (a()) {\n  b();\n} else if (a()) {\n  c();\n}\n",
            "if (a) {\n  b();\n} else if (a.b) {\n  c();\n}\n",
        ],
    );
}

#[test]
fn useless_catch() {
    check(
        "useless-catch",
        &["try {\n  a();\n} catch (e) {\n  throw e;\n}\n"],
        &[
            "try {\n  a();\n} catch (e) {\n  throw new A(e);\n}\n",
            "try {\n  a();\n} catch (e) {\n  b();\n  throw e;\n}\n",
            "a.catch((e) => {\n  throw e;\n});\n",
        ],
    );
}

#[test]
fn missing_throw() {
    check(
        "missing-raise",
        &[
            "if (a) {\n  new Error('b');\n}\n",
            "new TypeError(`a ${b}`);\n",
        ],
        &[
            "throw new Error('b');\n",
            "const a = new Error('b');\n",
            "f(new Error('b'));\n",
            "new Error('b').show();\n",
            "new Worker('b');\n",
        ],
    );
}

#[test]
fn missing_interpolation() {
    check(
        "missing-interpolation",
        &[
            "throw new Error('no ${a}');\n",
            "console.error(\"no ${a.b}\");\n",
        ],
        &[
            "throw new Error(`no ${a}`);\n",
            "throw new Error('no {a}');\n",
            "run('echo ${HOME}');\n",
            "logger.info('${a}');\n",
        ],
    );
}

#[test]
fn useless_expression() {
    check(
        "useless-expression",
        &[
            "a.b === c;\n",
            "expect(a).toBeNull;\n",
            "expect(f(a)).not.toBeNull;\n",
        ],
        &[
            "expect(a).toBeNull();\n",
            "expect(a).to.be.true;\n",
            "for (a; b === c; d) {\n  e();\n}\n",
            "a === b && c();\n",
            "const x = a === b;\n",
            "a.offsetHeight;\n",
        ],
    );
    assert_silent(
        "a.tsx",
        "useless-expression",
        &["const x = <a b={c === d ? e : f}>{g === h}</a>;\n"],
    );
}

#[test]
fn missing_return() {
    check(
        "missing-return",
        &[
            "a.map((b) => {\n  c(b);\n});\n",
            "a.b().filter(function (c) {\n  c.d;\n});\n",
            "a.some(b => { c(b); });\n",
        ],
        &[
            "a.map((b) => {\n  return c(b);\n});\n",
            "a.map((b) => c(b));\n",
            "a.map((b) => ({ c: b }));\n",
            "await Promise.all(a.map(async (b) => {\n  await c(b);\n}));\n",
            "a.forEach((b) => {\n  c(b);\n});\n",
            "a.map((b) => {\n  throw b;\n});\n",
            "a.map(() => {});\n",
            "a.map(b, () => {\n  c();\n});\n",
        ],
    );
}

#[test]
fn unused_variable() {
    let module = |body: &str| format!("export {{}};\n{body}\n");
    for broken in [
        "const a = f();",
        "let a: string;",
        "const { a } = f();",
        "const { b: a } = f();",
        "const { ...a } = f();",
        "const [, a] = f();",
        "const { [b]: a } = f(b);",
        "function a() {}",
        "async function a() {}",
        "class A {}",
        "type A = string;",
        "interface A {\n  a: string;\n}",
        "enum A {\n  B,\n}",
        "let a = 1;\na = 2;",
        "try {\n  f();\n} catch (e) {\n  g();\n}",
        "f(() => {\n  const a = 1;\n});\nf(a);",
        "function f(a: { b: string }) {}\nf({ b: 1 });\nconst b = 1;",
        "f();\nconst x = 1, y = 2;\nf(x);",
    ] {
        assert_fires("a.ts", "unused-variable", &[&module(broken)]);
    }
    for fine in [
        "const a = f();\ng(a);",
        "g(() => a);\nconst a = f();",
        "const _a = f();",
        "export const a = f();",
        "const { a, ...b } = f();\ng(b);",
        "const [a, b] = f();\ng(b);",
        "const { a = b ? c : d } = f();\ng(a);",
        "for (const a of b) {\n  c();\n}",
        "const a = [1] as const;\nf(a);",
        "f({ var: 1, a: 2 });",
        "const a = 1;\nf(`${a}`);",
        "type A = string;\nexport type B = A[];",
        "declare global {\n  interface Window {\n    a: string;\n  }\n}",
        "declare const a: string;",
        "f(function a() {});",
        "const a = 1;\neval('a');",
        "/** Uses {@link a}. */\nfunction b() {}\nconst a = 1;\nb();",
        "if (a) {\n  var b = 1;\n}\nf(b);",
        "try {\n  f();\n} catch (e) {\n  g(e);\n}",
        "const { b: a } = f();\ng({ a });",
    ] {
        assert_silent("a.ts", "unused-variable", &[&module(fine)]);
    }
    assert_silent("a.js", "unused-variable", &["function a() {}\n"]);
    assert_silent(
        "a.d.ts",
        "unused-variable",
        &["export {};\nconst a: string;\n"],
    );
}

#[test]
fn unused_variable_reads_the_markup_of_a_component() {
    let svelte = "<script>\n  const a = 1;\n  const b = 2;\n</script>\n\n<p>{a}</p>\n";
    assert_eq!(lint("a.svelte", svelte), [("unused-variable", 3)]);
    let bindable = "<script>\n  let { a = $bindable(), b } = $props();\n  a = b;\n</script>\n";
    assert_silent("a.svelte", "unused-variable", &[bindable]);
    let vue = "<script setup>\nconst fooBar = 1;\nconst b = 2;\n</script>\n\n<template><p :foo-bar=\"1\" /></template>\n";
    assert_eq!(lint("a.vue", vue), [("unused-variable", 3)]);
}
