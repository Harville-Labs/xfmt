use std::{
    path::Path,
    time::{Duration, Instant},
};

use xfmt_lint::Cases;
use xfmt_syntax::{Scanner, for_path};

fn read(path: &str, source: &str) -> Cases {
    let (_, syntax) = for_path(Path::new(path)).unwrap();
    let mut spans = Vec::new();
    Scanner::new(syntax).scan(source.as_bytes(), |span| spans.push(span));
    Cases::read(syntax, source.as_bytes(), &spans)
}

/// The name of each test, how many checks it has, and whether it is skipped.
fn cases(path: &str, source: &str) -> Vec<(String, usize, bool)> {
    let cases = read(path, source).list.into_iter();
    let cases = cases.map(|case| (case.name, case.assertions.len(), case.is_skipped));
    cases.collect()
}

#[test]
fn tests_are_named_with_their_groups() {
    let script = "describe('a', () => {\n  describe.skip('b', () => { it('c', () => { expect(d).toBe(1) }) })\n  test.each([1])('e %s', (f) => { expect(f); expect(f) })\n})\ntest('g')\n";
    assert_eq!(
        cases("a.test.ts", script),
        [
            ("a > b > c".to_owned(), 1, true),
            ("a > e %s".to_owned(), 2, false),
        ]
    );
    let python = "class TestA:\n    def test_b(self):\n        with pytest.raises(E): c()\n\nasync def test_d():\n    assert (\n        e\n    )\n    assert f\ndef helper(): pass\n";
    assert_eq!(
        cases("test_a.py", python),
        [
            ("TestA.test_b".to_owned(), 1, false),
            ("test_d".to_owned(), 2, false),
        ]
    );
}

#[test]
fn every_prefix_of_a_test_file_is_read_without_failing() {
    for (path, source) in [
        (
            "a.test.ts",
            "describe.each`a`('b', () => { it.skip('c', async () => { expect(d.e).f.g(1) }) })",
        ),
        (
            "a_test.go",
            "func TestA(t *testing.T) {\n\tt.Skip(\"b\")\n\tt.Errorf(\"c\", d)\n\trequire.Equal(t, 1, e)\n}\n",
        ),
        (
            "a.rs",
            "#[cfg(a)]\n#[tokio::test(b = 1)]\n#[ignore = \"c\"]\nasync fn d() -> E {\n    f::expect!(g);\n}\n",
        ),
        (
            "a.swift",
            "@Suite struct A {\n  @Test(.disabled(\"b\")) func c() throws { throw XCTSkip(\"d\"); #expect(e) }\n}\n",
        ),
        (
            "a.py",
            "@a.skip(b)\nclass C:\n    @d\n    async def test_e(self):\n        self.skipTest('f')\n        assert g, (h)\n",
        ),
    ] {
        for end in 0..source.len() {
            read(path, &source[..end]);
            read(path, &source[end..]);
        }
    }
}

#[test]
fn deep_or_repetitive_tests_take_linear_time() {
    let many = 15_000;
    for (path, part, end) in [
        ("a.test.ts", "describe(\"a\", ", ")"),
        ("a.test.ts", "it.each(", ")"),
        ("a.test.ts", "expect(", ")"),
        ("a.rs", "#[a] ", ""),
        ("a.rs", "#[test] fn a ", ""),
        ("a_test.go", "func TestA\n", ""),
        ("a_test.go", "func TestA(t a) {\n", "}\n"),
        ("a.swift", "@Test func a", ""),
        ("a.py", "def test_a(", ")"),
        ("a.py", "assert (", ")"),
    ] {
        for source in [part.repeat(many), part.repeat(many) + &end.repeat(many)] {
            let start = Instant::now();
            read(path, &source);
            let taken = start.elapsed();
            assert!(
                taken < Duration::from_secs(5),
                "{path} {part} took {taken:?}"
            );
        }
    }
}
