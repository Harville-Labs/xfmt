use xfmt_lint::{Limits, Linter};

use crate::support::{assert_fires, assert_silent, findings_of, lint};

const LENGTH: &str = "function-length";
const COUNT: &str = "parameter-count";

fn body(lines: usize, line: &str) -> String {
    format!("{line}\n").repeat(lines)
}

#[test]
fn a_function_may_have_a_hundred_lines_of_code() {
    let cases = [
        ("a.py", "def f(a):\n", "    a.b()", ""),
        ("a.rs", "fn f(a: A) {\n", "a.b();", "}\n"),
        ("a.ts", "function f(a: A) {\n", "a.b();", "}\n"),
        (
            "a.ts",
            "export const f = async (a: A): Promise<{ b: B }> => {\n",
            "a.b();",
            "};\n",
        ),
        (
            "a.ts",
            "class A {\n  f(a: A): { b: B } {\n",
            "a.b();",
            "}\n}\n",
        ),
        ("a.ts", "app.get('/', (a) => {\n", "a.b();", "});\n"),
        ("a.c", "static struct A *f(int a) {\n", "a.b();", "}\n"),
        (
            "a.cc",
            "namespace a {\nA::A(int a) : b(a), c{a} {\n",
            "a.b();",
            "}\n}\n",
        ),
        (
            "a.java",
            "class A {\n  @B(\"c\") public D f(int a) throws E {\n",
            "a.b();",
            "}\n}\n",
        ),
        (
            "a.cs",
            "class A {\n  public D F(int a) {\n",
            "a.b();",
            "}\n}\n",
        ),
        ("a.kt", "fun f(a: A): B {\n", "a.b()", "}\n"),
        ("a.swift", "func f(a: A) -> B {\n", "a.b()", "}\n"),
        ("a.zig", "fn f(a: A) !void {\n", "a.b();", "}\n"),
    ];
    for (path, open, line, close) in cases {
        let of = |lines| format!("{open}{}{close}", body(lines, line));
        assert_fires(path, LENGTH, &[&of(101)]);
        assert_silent(path, LENGTH, &[&of(100)]);
    }
}

#[test]
fn only_statements_count_as_lines_of_code() {
    let blank = body(200, "");
    let table = body(200, "    [\"a\", 1],");
    let markup = body(200, "<A b={c} />");
    assert_silent(
        "a.py",
        LENGTH,
        &[&format!(
            "def f():\n    a = [\n{table}    ]\n{blank}    return a\n"
        )],
    );
    assert_silent(
        "a.tsx",
        LENGTH,
        &[&format!(
            "function F() {{\n{blank}const a = [\n{table}];\nreturn (\n<>\n{markup}</>\n);\n}}\n"
        )],
    );
}

#[test]
fn a_function_with_a_name_does_not_count_towards_the_one_around_it() {
    let inner = body(60, "a.b();");
    let named = format!(
        "function f() {{\nfunction g() {{\n{inner}}}\nconst h = () => {{\n{inner}}};\n}}\n"
    );
    let unnamed =
        format!("function f() {{\na(() => {{\n{inner}}});\nb(() => {{\n{inner}}});\n}}\n");
    assert_silent("a.ts", LENGTH, &[&named]);
    assert_fires("a.ts", LENGTH, &[&unnamed]);
    let inner = body(60, "        a.b()");
    let python = format!("def f():\n    def g():\n{inner}    def h():\n{inner}    return g, h\n");
    assert_silent("a.py", LENGTH, &[&python]);
}

#[test]
fn a_test_may_be_long() {
    let long = body(101, "a.b();");
    let function = format!("fn f() {{\n{long}}}\n");
    let marks = ["#[test]\n", "#[tokio::test(flavor = \"a\")]\nasync "];
    for mark in marks {
        assert_silent("a.rs", LENGTH, &[&format!("{mark}{function}")]);
    }
    assert_silent(
        "a.rs",
        LENGTH,
        &[&format!("#[cfg(test)]\nmod tests {{\n{function}}}\n")],
    );
    assert_silent("tests/a.rs", LENGTH, &[&function]);
    assert_fires("a.rs", LENGTH, &[&format!("#[cfg(not(test))]\n{function}")]);
    assert_fires(
        "a.rs",
        LENGTH,
        &[&format!("#[test]\nfn g() {{}}\n{function}")],
    );
}

#[test]
fn branches_of_the_preprocessor_count_once() {
    let source = "int f(int a) {\n#if A\n  if (a) {\n#else\n  if (!a) {\n#endif\n    b();\n  }\n}\nint g(int a, int b, int c, int d, int e, int f, int g, int h) {\n}\n";
    assert_eq!(lint("a.c", source), [(COUNT, 10)]);
}

#[test]
fn a_function_may_have_seven_parameters() {
    let fires = [
        ("a.py", "def f(a, b, c, d, e, f, g, h):\n    pass\n"),
        (
            "a.py",
            "class A:\n    def f(self, a, b, c, d: B[C, D], e, f, g, h):\n        pass\n",
        ),
        (
            "a.rs",
            "fn f<A: Fn(B) -> C>(a: A, b: B, c: C<D, E>, d: D, e: E, f: F, g: G, h: H) {}\n",
        ),
        (
            "a.ts",
            "const f = (a: A, b: B, c: C, d: D, e: E, f: F, g: G, h: H) => {\n  a();\n};\n",
        ),
        (
            "a.c",
            "int f(int a, int b, int c, int d, int e, int f, int g, int h) { return a; }\n",
        ),
    ];
    for (path, source) in fires {
        assert_fires(path, COUNT, &[source]);
    }
    let silent = [
        ("a.py", "def f(a, b, c, d, e, f, g):\n    pass\n"),
        (
            "a.rs",
            "fn f(&mut self, a: A, b: B, c: C, d: D<E, F>, e: E, f: F, g: G,) {}\n",
        ),
        (
            "a.ts",
            "function f({ a, b, c, d, e, f, g, h }: Options) {\n  a();\n}\n",
        ),
        (
            "a.c",
            "int f(int a, int b, int c, int d, int e, int f, int g, int h);\n",
        ),
        ("a.c", "int a(void) { return f(a, b, c, d, e, f, g, h); }\n"),
    ];
    for (path, source) in silent {
        assert_silent(path, COUNT, &[source]);
    }
}

#[test]
fn parameters_that_need_a_name_or_no_value_do_not_count() {
    assert_silent(
        "a.py",
        COUNT,
        &[
            "def f(a, b, /, *, c, d, e, f, g, h):\n    pass\n",
            "def f(a, b, *c, d, e, f, g, h, i):\n    pass\n",
            "def f(a, b=1, c=2, d=3, e=4, f=5, g=6, h=7):\n    pass\n",
            "@app.command()\ndef f(a, b, c, d, e, f, g, h):\n    pass\n",
        ],
    );
}

#[test]
fn a_signature_that_others_decide_is_not_reported() {
    let parameters = "a: A, b: B, c: C, d: D, e: E, f: F, g: G, h: H";
    let declared = format!("impl A for B {{\n    fn f(&self, {parameters}) {{}}\n}}\n");
    let exported = format!("extern \"C\" fn f({parameters}) {{}}\n");
    assert_silent("a.rs", COUNT, &[&declared, &exported]);
}

#[test]
fn a_component_may_have_a_limit_for_the_whole_file() {
    let of = |markup| format!("<script>\nf();\n</script>\n{}", body(markup, "<p>a</p>"));
    let mut linter = Linter::default();
    assert_eq!(findings_of(&mut linter, "a.svelte", &of(600)), []);
    linter.limits = Limits {
        component_lines: Some(500),
        ..Limits::default()
    };
    assert_eq!(findings_of(&mut linter, "a.svelte", &of(497)), []);
    let found = findings_of(&mut linter, "a.svelte", &of(498));
    assert_eq!((found.len(), found[0].rule.name()), (1, "file-length"));
}
