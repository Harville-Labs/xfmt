use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, findings};

const RULE: &str = "missing-assertion";

#[test]
fn a_python_test_that_checks_nothing_is_reported() {
    assert_fires(
        "test_a.py",
        RULE,
        &[
            "def test_export():\n    export(rows)\n",
            "def test_export():\n    \"\"\"Exports.\"\"\"\n    result = export(rows)\n    result.close()\n",
            "class TestExport:\n    def test_export(self):\n        self.client.flush()\n",
            "def test_export_works():\n    export(rows)\n",
            "def test_export_success():\n    export(rows)\n",
            "def test_export():\n    # Regression test for issue 12.\n    export(rows)\n",
        ],
    );
}

#[test]
fn a_python_test_that_may_check_is_left_alone() {
    assert_silent(
        "test_a.py",
        RULE,
        &[
            "def test_export():\n    assert export(rows)\n",
            "def test_export():\n    verify_export(rows)\n",
            "def test_export():\n    export(rows)\n    send.assert_called_once()\n",
            "def test_export():\n    with pytest.raises(ValueError):\n        export(rows)\n",
            "def run(a):\n    assert a\n\ndef test_export():\n    run(rows)\n",
            "from tests.support import run\n\ndef test_export():\n    run(rows)\n",
            "def test_export():\n    self.run(rows)\n",
            "@image_comparison(['a.png'])\ndef test_export():\n    export(rows)\n",
            "@pytest.mark.skip\ndef test_export():\n    export(rows)\n",
            "def test_export():\n    return export(rows).figure\n",
            "def test_import():\n    import package.module\n",
        ],
    );
    assert_silent("a.py", RULE, &["def test_export():\n    export(rows)\n"]);
}

#[test]
fn a_test_that_says_it_only_has_to_finish_is_left_alone() {
    for name in [
        "export_does_not_raise",
        "export_without_error",
        "no_crash_on_empty_rows",
        "smoke",
        "export_compiles",
    ] {
        assert_silent(
            "test_a.py",
            RULE,
            &[&format!("def test_{name}():\n    export(rows)\n")],
        );
        assert_silent(
            "tests/a.rs",
            RULE,
            &[&format!("#[test]\nfn {name}() {{\n    export(rows);\n}}\n")],
        );
    }
    assert_silent(
        "test_a.py",
        RULE,
        &[
            "def test_export():\n    # This used to crash.\n    export([])\n",
            "def test_export():\n    export([])  # should not raise\n",
        ],
    );
    assert_silent(
        "a.test.ts",
        RULE,
        &["test('exports empty rows without throwing', () => {\n  build(rows);\n});\n"],
    );
}

#[test]
fn a_typescript_test_that_checks_nothing_is_reported() {
    assert_fires(
        "a.test.ts",
        RULE,
        &[
            "test('exports rows', () => {\n  build(rows);\n});\n",
            "it('exports rows', async () => {\n  const page = await build(rows);\n  page.close();\n});\n",
            "it('exports rows', { timeout: 5 }, async function () {\n  build(rows);\n});\n",
        ],
    );
}

#[test]
fn a_typescript_test_that_may_check_is_left_alone() {
    assert_silent(
        "a.test.ts",
        RULE,
        &[
            "test('exports rows', () => {\n  expect(build(rows)).toBe(1);\n});\n",
            "test('exports rows', (t) => {\n  t.is(build(rows), 1);\n});\n",
            "test('exports rows', t => {\n  t.is(build(rows), 1);\n});\n",
            "function run(a) {\n  expect(a).toBe(1);\n}\ntest('exports rows', () => {\n  run(rows);\n});\n",
            "test('exports rows', () => {\n  schema.parse(rows);\n});\n",
            "test('exports rows', () => {\n  type _Row = Output<typeof schema>;\n  build(rows);\n});\n",
            "test('exports rows', () =>\n  build(rows, () => {\n    return 1;\n  }));\n",
            "test('exports rows', build(rows));\n",
        ],
    );
}

#[test]
fn a_rust_test_that_checks_nothing_is_reported() {
    assert_fires(
        "tests/a.rs",
        RULE,
        &[
            "#[test]\nfn exports_rows() {\n    export(&rows);\n}\n",
            "#[test]\nfn exports_rows() {\n    let page = Page::new();\n    page.export();\n}\n",
            "#[tokio::test]\nasync fn exports_rows() {\n    export(&rows).await;\n}\n",
        ],
    );
}

#[test]
fn a_rust_test_that_may_fail_is_left_alone() {
    assert_silent(
        "tests/a.rs",
        RULE,
        &[
            "#[test]\nfn exports_rows() {\n    assert_eq!(export(&rows), 1);\n}\n",
            "#[test]\nfn exports_rows() -> Result<(), Error> {\n    export(&rows)\n}\n",
            "#[test]\nfn exports_rows() {\n    export(&rows).unwrap();\n}\n",
            "#[test]\n#[should_panic]\nfn exports_rows() {\n    export(&rows);\n}\n",
            "#[test]\nfn exports_rows() {\n    round_trip!(rows);\n}\n",
            "#[test]\nfn exports_rows() {}\n",
            "#[test]\nfn exports_rows() {\n    let _ = export(&rows);\n}\n",
            "#[test]\nfn exports_rows() {\n    needs_send::<Page>();\n}\n",
            "use common::run;\n#[test]\nfn exports_rows() {\n    run(&rows);\n}\n",
            "fn run(a: u8) {\n    assert!(a > 1);\n}\n#[test]\nfn exports_rows() {\n    run(1);\n}\n",
            "fn exports_rows() {\n    export(&rows);\n}\n",
        ],
    );
}

#[test]
fn broken_and_repeated_tests_take_linear_time() {
    let started = Instant::now();
    for (path, part) in [
        ("test_a.py", "def test_a():\n"),
        ("test_a.py", "@a(\n"),
        ("test_a.py", "def test_a(): b(\n"),
        ("a.test.ts", "test('a', () => {"),
        ("a.test.ts", "test('a', function (("),
        ("a.test.ts", "test('a', t => { t"),
        ("tests/a.rs", "#[test]\nfn a() {"),
        ("tests/a.rs", "use tests::{"),
    ] {
        findings(path, &part.repeat(20_000));
        findings(path, part);
    }
    assert!(started.elapsed() < Duration::from_secs(20));
}
