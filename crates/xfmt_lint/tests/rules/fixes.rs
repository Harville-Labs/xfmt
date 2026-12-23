use crate::support::findings;

/// Applies fixes until none is left.
pub fn fixed(path: &str, source: &str) -> String {
    let mut source = source.to_owned();
    for _ in 0..8 {
        let Some(next) = xfmt_lint::apply(source.as_bytes(), &findings(path, &source)) else {
            return source;
        };
        source = String::from_utf8(next).unwrap();
    }
    unreachable!("fixes never settle:\n{source}");
}

pub fn assert_fixed(path: &str, cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        assert_eq!(fixed(path, source), *expected, "from:\n{source}");
    }
}

pub fn assert_kept(path: &str, sources: &[&str]) {
    for source in sources {
        assert_eq!(fixed(path, source), *source);
    }
}

#[test]
fn an_f_string_without_placeholders_loses_its_prefix() {
    assert_fixed(
        "a.py",
        &[
            ("x = f\"a\"\n", "x = \"a\"\n"),
            ("x = rF'{{a}}'\n", "x = r'{a}'\n"),
            ("x = f(f\"a\" \"b\")\n", "x = f(\"a\" \"b\")\n"),
        ],
    );
    assert_kept("a.py", &["def g():\n    f\"a\"\n", "f\"a\"\n"]);
}

#[test]
fn a_negated_membership_test_uses_the_operator_that_says_so() {
    assert_fixed(
        "a.py",
        &[
            ("x = not a in b\n", "x = a not in b\n"),
            ("x = not a.b(c)[d] is None\n", "x = a.b(c)[d] is not None\n"),
            ("if not (a in b):\n    c()\n", "if (a not in b):\n    c()\n"),
        ],
    );
    assert_kept(
        "a.py",
        &[
            "x = not a in b in c\n",
            "x = not a in b == c\n",
            "x = not (a in b) in c\n",
        ],
    );
}

#[test]
fn a_variable_that_never_changes_becomes_a_constant() {
    assert_fixed(
        "a.ts",
        &[
            (
                "let a = 1;\nexport default a;\n",
                "const a = 1;\nexport default a;\n",
            ),
            (
                "function f() {\n  let a = 1;\n  return a;\n}\n",
                "function f() {\n  const a = 1;\n  return a;\n}\n",
            ),
        ],
    );
    assert_kept(
        "a.ts",
        &[
            "let shared_with_other_scripts = 1;\n",
            "let a = 1;\nfor ([a] of b) f(a);\nexport default a;\n",
            "let a = 1;\nfor ({ a } of b) f(a);\nexport default a;\n",
            "let a = 1;\neval(\"a = 2\");\nexport default a;\n",
        ],
    );
}

#[test]
fn a_last_return_of_a_plain_value_is_dropped() {
    assert_fixed(
        "a.rs",
        &[
            (
                "fn f() -> u8 {\n    g();\n    return a.b;\n}\n",
                "fn f() -> u8 {\n    g();\n    a.b\n}\n",
            ),
            (
                "fn f() -> R {\n    return Ok(());\n}\n",
                "fn f() -> R {\n    Ok(())\n}\n",
            ),
        ],
    );
    assert_kept(
        "a.rs",
        &[
            "fn f() -> u8 {\n    return a.lock().b;\n}\n",
            "fn f() -> u8 {\n    #[cfg(a)]\n    return 1;\n}\n",
            "macro_rules! a {\n    () => { fn f() -> u8 { return 1; } };\n}\n",
            "a! { fn f() -> u8 { return 1; } }\n",
            "fn f() -> u8 {\n    return 1 /* why */;\n}\n",
        ],
    );
}

#[test]
fn a_field_named_twice_is_written_once() {
    assert_fixed(
        "a.rs",
        &[
            (
                "fn f() { let a = A { b: b, c: 1 }; }\n",
                "fn f() { let a = A { b, c: 1 }; }\n",
            ),
            (
                "fn f() -> A { g(a::A { b: b }) }\n",
                "fn f() -> A { g(a::A { b }) }\n",
            ),
        ],
    );
    assert_kept(
        "a.rs",
        &[
            "enum A { B { str: str } }\n",
            "fn f() { quote!(A { b: b }) }\n",
            "fn f() { let a = A { b: /* why */ b }; }\n",
        ],
    );
}

#[test]
fn an_unused_caught_error_is_dropped() {
    assert_fixed(
        "a.ts",
        &[(
            "try {\n  f();\n} catch (e: unknown) {\n  g();\n}\n",
            "try {\n  f();\n} catch {\n  g();\n}\n",
        )],
    );
    assert_kept(
        "a.ts",
        &[
            "try {\n  f();\n} catch (e) {\n  g(e);\n}\n",
            "try {\n  f();\n} catch (e /* why */) {\n  g();\n}\n",
            "try {\n  f();\n} catch (_) {\n  g();\n}\n",
        ],
    );
}
