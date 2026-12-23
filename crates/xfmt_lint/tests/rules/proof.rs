use crate::support::{assert_fires, assert_silent};

const EMPTY: &str = "empty-test";
const CONSTANT: &str = "constant-assertion";

#[test]
fn a_test_without_a_statement_is_reported() {
    let fires = [
        ("test_a.py", "def test_a():\n    pass\n"),
        (
            "test_a.py",
            "class TestA:\n    async def test_a(self):\n        \"\"\"Checks a.\"\"\"\n",
        ),
        (
            "test_a.py",
            "class A(unittest.TestCase):\n    def test_a(self):\n        ...\n",
        ),
        ("a.test.ts", "it('adds', () => {});\n"),
        (
            "a.spec.ts",
            "test.each([1, 2])('adds %d', async (a) => {});\n",
        ),
        (
            "a.test.ts",
            "describe('a', () => {\n  test('adds', { timeout: 5 }, function () {});\n});\n",
        ),
    ];
    for (path, source) in fires {
        assert_fires(path, EMPTY, &[source]);
    }
    let silent = [
        (
            "test_a.py",
            "class TestA(TestB):\n    def test_a(self):\n        pass\n",
        ),
        ("test_a.py", "@pytest.fixture\ndef test_a():\n    pass\n"),
        ("test_a.py", "def test_a():\n    run()\n"),
        ("a.py", "def test_a():\n    pass\n"),
        (
            "a.test.ts",
            "it.todo('adds');\nit('runs', () => {\n  run();\n});\n",
        ),
        ("a.ts", "test('adds', () => {});\n"),
        ("a.rs", "#[test]\nfn compiles() {}\n"),
    ];
    for (path, source) in silent {
        assert_silent(path, EMPTY, &[source]);
    }
}

#[test]
fn a_test_that_only_prints_its_result_is_reported() {
    let fires = [
        (
            "test_a.py",
            "def test_a():\n    result = add(1, 2)\n    print(result)\n",
        ),
        (
            "a.test.ts",
            "test('adds', async () => {\n  const result = await add(1, 2);\n  console.log(result);\n});\n",
        ),
        (
            "a.rs",
            "#[tokio::test]\nasync fn adds() {\n    println!(\"{:?}\", add(1, 2));\n}\n",
        ),
    ];
    for (path, source) in fires {
        assert_fires(path, EMPTY, &[source]);
    }
    let silent = [
        (
            "test_a.py",
            "def test_a():\n    assert add(1, 2) == 3\n    print(add)\n",
        ),
        ("test_a.py", "def test_a(capsys):\n    print(a, file=out)\n"),
        (
            "test_a.py",
            "def run(a):\n    assert a\n\ndef test_a():\n    print(run(1))\n",
        ),
        (
            "test_a.py",
            "from .tools import run\n\ndef test_a():\n    print(run(1))\n",
        ),
        (
            "test_a.py",
            "from tests.a import (\n    run,\n)\n\ndef test_a():\n    print(run(1))\n",
        ),
        (
            "test_a.py",
            "class TestA:\n    def test_a(self):\n        print(self.run(1))\n",
        ),
        ("test_a.py", "def test_a(run):\n    print(run(1))\n"),
        (
            "a.test.ts",
            "import { run } from './helpers';\ntest('a', () => {\n  console.log(run(1));\n});\n",
        ),
        (
            "a.rs",
            "#[test]\nfn adds() -> Result<(), Error> {\n    println!(\"{}\", a);\n}\n",
        ),
        (
            "a.rs",
            "#[test]\nfn adds() {\n    let a = b().unwrap();\n    println!(\"{}\", a);\n}\n",
        ),
        (
            "a.rs",
            "#[test]\n#[should_panic]\nfn adds() {\n    println!(\"{}\", add(1));\n}\n",
        ),
    ];
    for (path, source) in silent {
        assert_silent(path, EMPTY, &[source]);
    }
}

#[test]
fn a_check_that_may_never_run_is_reported() {
    assert_fires(
        "a.test.ts",
        EMPTY,
        &[
            "it('fails', () => {\n  try {\n    parse('a');\n  } catch (error) {\n    expect(error.name).toBe('A');\n  }\n});\n",
            "it('fails', () => {\n  expect(run()).rejects.toThrow('a');\n});\n",
        ],
    );
    assert_silent(
        "a.test.ts",
        EMPTY,
        &[
            "it('fails', () => {\n  expect.assertions(1);\n  try {\n    parse('a');\n  } catch (error) {\n    expect(error).toBe(1);\n  }\n});\n",
            "it('fails', () => {\n  try {\n    parse('a');\n    throw new Error('b');\n  } catch (error) {\n    expect(error).toBe(1);\n  }\n});\n",
            "it('fails', async () => {\n  await expect(run()).rejects.toThrow('a');\n});\n",
            "it('fails', () => expect(run()).resolves.toBe(1));\n",
            "it('fails', () => {\n  return expect(run()).resolves.toBe(1);\n});\n",
        ],
    );
}

#[test]
fn an_assertion_that_is_always_true_is_reported() {
    let cases: [(&str, &[&str], &[&str]); 4] = [
        (
            "test_a.py",
            &[
                "assert True\n",
                "assert True, 'a'\n",
                "assert 23, 31 == key(1)\n",
                "assert run() or True\n",
                "assert len(run(a)) >= 0\n",
                "self.assertTrue(True)\n",
                "self.assertEqual(1, 1)\n",
            ],
            &[
                "assert False\n",
                "assert a or b\n",
                "assert len(a) >= 1\n",
                "assert len(a) - len(b) >= 0\n",
                "assert (True if a else b)\n",
                "self.assertTrue(a)\n",
                "self.assertEqual(1, 2)\n",
            ],
        ),
        (
            "a.test.ts",
            &[
                "expect(true).toBe(true);\n",
                "expect(1).toEqual(1);\n",
                "expect(true).toBeTruthy();\n",
                "expect(run().length).toBeGreaterThanOrEqual(0);\n",
                "assert(true);\n",
                "assert.strictEqual('a', 'a');\n",
            ],
            &[
                "expect(a).toBe(true);\n",
                "expect(true).toBe(false);\n",
                "expect(1).not.toBe(1);\n",
                "expect(a.length - b.length).toBeGreaterThanOrEqual(0);\n",
                "assert.ok(a);\n",
            ],
        ),
        (
            "a.rs",
            &[
                "assert!(true);\n",
                "assert_eq!(1, 1);\n",
                "assert!(a.len() >= 0);\n",
                "assert!(a || true);\n",
            ],
            &[
                "assert!(a);\n",
                "assert_eq!(a, 1);\n",
                "assert!(false);\n",
                "match a {\n    1 => assert!(true),\n}\n",
            ],
        ),
        (
            "a_test.cc",
            &["EXPECT_TRUE(true);\n", "ASSERT_EQ(1, 1);\n"],
            &["EXPECT_TRUE(a);\n", "SUCCEED();\n"],
        ),
    ];
    for (path, fires, silent) in cases {
        assert_fires(path, CONSTANT, fires);
        assert_silent(path, CONSTANT, silent);
    }
}
