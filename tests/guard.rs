#![allow(clippy::unwrap_used)]

mod support;

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use tempfile::TempDir;

use self::support::folder;

const ASKED: (&str, &str) = ("xfmt.toml", "no-weakened-checks = true\n");
const TOTAL: &str = "def total(prices):\n    return sum(prices)\n";
const TOTAL_TEST: &str = "from shop import total\n\n\ndef test_total_of_two():\n    basket = [3, 4]\n    assert total(basket) == 7\n    assert total([]) == 0\n";

fn git(folder: &Path, arguments: &[&str]) {
    let identity = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
    let output = Command::new("git")
        .args(identity)
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// A repository on a branch that starts where `main` is.
fn branch(files: &[(&str, &str)]) -> TempDir {
    let folder = folder(files);
    git(folder.path(), &["init", "--quiet"]);
    commit(folder.path(), "feat: start");
    git(folder.path(), &["checkout", "--quiet", "-b", "work"]);
    folder
}

fn commit(folder: &Path, message: &str) {
    git(folder, &["add", "--all"]);
    git(folder, &["commit", "--quiet", "-m", message]);
}

fn write(folder: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        fs::write(folder.join(path), text).unwrap();
    }
}

fn run(folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg("--check")
        .args(arguments)
        .current_dir(folder)
        .env_remove("GITHUB_BASE_REF")
        .env_remove("CI_MERGE_REQUEST_DIFF_BASE_SHA")
        .output()
        .unwrap()
}

/// What xfmt says about weaker checks, without how to go on.
fn found(folder: &Path, arguments: &[&str]) -> Vec<String> {
    let output = run(folder, arguments);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines = stdout.lines().filter_map(|line| {
        let (line, _) = line.split_once(" Undo it, or put ")?;
        Some(
            line.trim_start_matches("./")
                .replace("weakened-check: ", ""),
        )
    });
    lines.collect()
}

/// Changes `before` to `after` on a branch, and returns what that weakened.
fn compare(before: &[(&str, &str)], after: &[(&str, &str)]) -> Vec<String> {
    let folder = branch(&[&[ASKED], before].concat());
    for (path, _) in before {
        fs::remove_file(folder.path().join(path)).unwrap();
    }
    write(folder.path(), after);
    found(folder.path(), &["."])
}

#[test]
fn a_deleted_test_is_reported_while_its_code_is_still_there() {
    let before = [("shop.py", TOTAL), ("test_shop.py", TOTAL_TEST)];
    assert_eq!(
        compare(&before, &[("shop.py", TOTAL)]),
        ["test_shop.py:1:1 The test `test_total_of_two` is gone."]
    );
    let other = "def count(items):\n    return len(items)\n";
    assert_eq!(compare(&before, &[("shop.py", other)]), [""; 0]);
}

#[test]
fn the_finding_says_how_to_undo_or_explain_it() {
    let folder = branch(&[ASKED, ("shop.py", TOTAL), ("test_shop.py", TOTAL_TEST)]);
    fs::remove_file(folder.path().join("test_shop.py")).unwrap();
    let output = run(folder.path(), &["--only", "weakened-check", "."]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "./test_shop.py:1:1 weakened-check: The test `test_total_of_two` is gone. Undo it, or put `Weakened-check: test_shop.py REASON` in a commit message.\n"
    );
}

#[test]
fn a_reason_in_a_commit_message_accepts_the_file_it_names() {
    let folder = branch(&[ASKED, ("shop.py", TOTAL), ("test_shop.py", TOTAL_TEST)]);
    fs::remove_file(folder.path().join("test_shop.py")).unwrap();
    commit(folder.path(), "test: drop\n\nWeakened-check: test_shop.py");
    assert_eq!(found(folder.path(), &["."]).len(), 1);
    let reason = "docs: say why\n\nWeakened-check: test_shop.py The end-to-end test covers it.";
    git(
        folder.path(),
        &["commit", "--quiet", "--allow-empty", "-m", reason],
    );
    assert_eq!(found(folder.path(), &["."]), [""; 0]);
}

#[test]
fn a_renamed_moved_or_parametrized_test_is_silent() {
    let before = [("shop.py", TOTAL), ("test_shop.py", TOTAL_TEST)];
    let renamed = TOTAL_TEST.replace("test_total_of_two", "test_total_adds_up");
    let parametrized = "import pytest\n\nfrom shop import total\n\n\n@pytest.mark.parametrize((\"basket\", \"sum\"), [([3, 4], 7), ([], 0)])\ndef test_total(basket, sum):\n    assert total(basket) == sum\n";
    for (path, test) in [
        ("test_shop.py", renamed.as_str()),
        ("test_cart.py", TOTAL_TEST),
        ("test_shop.py", parametrized),
    ] {
        assert_eq!(
            compare(&before, &[("shop.py", TOTAL), (path, test)]),
            [""; 0],
            "{test}"
        );
    }
}

#[test]
fn a_lost_assertion_is_reported_unless_it_moved() {
    let before = [("shop.py", TOTAL), ("test_shop.py", TOTAL_TEST)];
    let weaker = TOTAL_TEST.replace("    assert total([]) == 0\n", "");
    let split = format!("{weaker}\n\ndef test_total_of_none():\n    assert total([]) == 0\n");
    let merged = TOTAL_TEST.replace(
        "    assert total(basket) == 7\n    assert total([]) == 0\n",
        "    assert (total(basket), total([])) == (7, 0)\n",
    );
    let after = |test: &str| compare(&before, &[("shop.py", TOTAL), ("test_shop.py", test)]);
    assert_eq!(
        after(&weaker),
        ["test_shop.py:4:5 The test `test_total_of_two` lost 1 check."]
    );
    assert_eq!(after(&split), [""; 0]);
    assert_eq!(after(&merged), [""; 0]);
}

#[test]
fn a_test_that_is_turned_off_is_reported_in_every_language() {
    let cases = [
        (
            "test_a.py",
            "def test_a():\n    assert run() == 1\n",
            "import pytest\n\n\n@pytest.mark.skip(reason=\"flaky\")\ndef test_a():\n    assert run() == 1\n",
            "test_a.py:5:5 The test `test_a` no longer counts.",
        ),
        (
            "test_b.py",
            "class TestB(TestCase):\n    def test_b(self):\n        self.assertEqual(run(), 1)\n",
            "class TestB(TestCase):\n    def test_b(self):\n        self.skipTest(\"flaky\")\n        self.assertEqual(run(), 1)\n",
            "test_b.py:2:9 The test `TestB.test_b` no longer counts.",
        ),
        (
            "a.test.ts",
            "describe(\"a\", () => {\n  it(\"runs\", () => {\n    expect(run()).toBe(1);\n  });\n});\n",
            "describe(\"a\", () => {\n  it.skip(\"runs\", () => {\n    expect(run()).toBe(1);\n  });\n});\n",
            "a.test.ts:2:3 The test `a > runs` no longer counts.",
        ),
        (
            "a_test.go",
            "package a\n\nfunc TestRun(t *testing.T) {\n\txpt.Expect(t, Run())\n}\n",
            "package a\n\nfunc TestRun(t *testing.T) {\n\tt.Skip(\"flaky\")\n\txpt.Expect(t, Run())\n}\n",
            "a_test.go:3:6 The test `TestRun` no longer counts.",
        ),
        (
            "a.rs",
            "#[test]\nfn runs() {\n    expect!(run());\n}\n",
            "#[test]\n#[ignore]\nfn runs() {\n    expect!(run());\n}\n",
            "a.rs:3:4 The test `runs` no longer counts.",
        ),
        (
            "ATests.swift",
            "@Test func runs() {\n    #expect(run() == 1)\n}\n",
            "@Test(.disabled(\"flaky\")) func runs() {\n    #expect(run() == 1)\n}\n",
            "ATests.swift:1:32 The test `runs` no longer counts.",
        ),
    ];
    for (path, before, after, expected) in cases {
        assert_eq!(compare(&[(path, before)], &[(path, after)]), [expected]);
        assert_eq!(compare(&[(path, after)], &[(path, before)]), [""; 0]);
    }
}

#[test]
fn a_test_that_is_off_only_on_some_platforms_is_silent() {
    let cases = [
        (
            "test_a.py",
            "def test_a():\n    assert run() == 1\n",
            "@pytest.mark.skipif(sys.platform == \"win32\", reason=\"no pty\")\ndef test_a():\n    assert run() == 1\n",
        ),
        (
            "a_test.go",
            "package a\n\nfunc TestRun(t *testing.T) {\n\txpt.Expect(t, Run())\n}\n",
            "package a\n\nfunc TestRun(t *testing.T) {\n\tif testing.Short() {\n\t\tt.Skip(\"slow\")\n\t}\n\txpt.Expect(t, Run())\n}\n",
        ),
    ];
    for (path, before, after) in cases {
        assert_eq!(compare(&[(path, before)], &[(path, after)]), [""; 0]);
    }
}

#[test]
fn a_lost_assertion_is_reported_in_every_language() {
    let cases = [
        (
            "a.test.ts",
            "test(\"runs\", () => {\n  expect(run()).toBe(1);\n  expect(stop()).toBe(2);\n});\n",
            "  expect(stop()).toBe(2);\n",
            "a.test.ts:1:1 The test `runs` lost 1 check.",
        ),
        (
            "a_test.go",
            "package a\n\nfunc TestRun(t *testing.T) {\n\txpt.Expect(t, Run())\n\tif Stop() != 2 {\n\t\tt.Errorf(\"got %d\", Stop())\n\t}\n}\n",
            "\tif Stop() != 2 {\n\t\tt.Errorf(\"got %d\", Stop())\n\t}\n",
            "a_test.go:3:6 The test `TestRun` lost 1 check.",
        ),
        (
            "b_test.go",
            "package b\n\nfunc TestRun(t *testing.T) {\n\tif Run() {\n\t\tt.Fatal(\"it should not have run\")\n\t}\n\tif Stop() {\n\t\tt.Fatal(\"it should not have stopped\")\n\t}\n}\n",
            "\tif Stop() {\n\t\tt.Fatal(\"it should not have stopped\")\n\t}\n",
            "b_test.go:3:6 The test `TestRun` lost 1 check.",
        ),
        (
            "a.rs",
            "#[test]\nfn runs() {\n    assert_eq!(run(), 1);\n    assert!(stop());\n}\n",
            "    assert!(stop());\n",
            "a.rs:2:4 The test `runs` lost 1 check.",
        ),
        (
            "ATests.swift",
            "final class ATests: XCTestCase {\n    func testRuns() {\n        XCTAssertEqual(run(), 1)\n        XCTAssertTrue(stop())\n    }\n}\n",
            "        XCTAssertTrue(stop())\n",
            "ATests.swift:2:10 The test `testRuns` lost 1 check.",
        ),
    ];
    for (path, before, check, expected) in cases {
        let after = before.replace(check, "");
        assert_eq!(compare(&[(path, before)], &[(path, &after)]), [expected]);
    }
}

#[test]
fn the_expectations_that_xctest_waits_for_are_no_checks() {
    let before = "final class ATests: XCTestCase {\n    func testRuns() {\n        let done = self.expectation(description: \"a\")\n        XCTAssertEqual(run(done), 1)\n    }\n}\n";
    let after = before.replace(
        "        let done = self.expectation(description: \"a\")\n",
        "",
    );
    assert_eq!(
        compare(&[("ATests.swift", before)], &[("ATests.swift", &after)]),
        [""; 0]
    );
}

#[test]
fn turning_the_rule_off_is_reported_with_base() {
    let folder = branch(&[ASKED]);
    write(folder.path(), &[("xfmt.toml", "")]);
    assert_eq!(found(folder.path(), &["."]), [""; 0]);
    assert_eq!(
        found(folder.path(), &["--base", "main", "."]),
        ["xfmt.toml:1:1 `no-weakened-checks` is no longer on."]
    );
}

#[test]
fn an_allowance_in_the_same_branch_does_not_hide_itself() {
    let folder = branch(&[ASKED]);
    let settings = "no-weakened-checks = true\n[[allow]]\nrule = \"weakened-check\"\npaths = [\"*\"]\nreason = \"a\"\n";
    write(folder.path(), &[("xfmt.toml", settings)]);
    assert_eq!(
        found(folder.path(), &["."]),
        ["xfmt.toml:4:1 `allow.weakened-check.paths` now has `*`."]
    );
}

#[test]
fn settings_in_a_subfolder_are_compared_with_those_around_it() {
    let root = "no-weakened-checks = true\n[limits]\nfile-lines = 800\n";
    let folder = branch(&[("xfmt.toml", root), ("web/a.py", ""), ("api/a.py", "")]);
    let loose = "exclude = [\"*\"]\n[limits]\nfile-lines = 900\n[[allow]]\nrule = \"weakened-check\"\npaths = [\"*\"]\nreason = \"a\"\n";
    let strict = "[limits]\nfile-lines = 700\n";
    write(
        folder.path(),
        &[("web/xfmt.toml", loose), ("api/xfmt.toml", strict)],
    );
    assert_eq!(
        found(folder.path(), &["."]),
        [
            "web/xfmt.toml:3:1 `limits.file-lines` went from 800 to 900.",
            "web/xfmt.toml:6:1 `allow.weakened-check.paths` now has `*`.",
            "web/xfmt.toml:1:1 `exclude` now has `*`.",
        ]
    );
    commit(folder.path(), "feat: add them");
    git(folder.path(), &["branch", "--force", "main"]);
    fs::remove_file(folder.path().join("api/xfmt.toml")).unwrap();
    assert_eq!(
        found(folder.path(), &["."]),
        ["api/xfmt.toml:1:1 `limits.file-lines` went from 700 to 800."]
    );
}

#[test]
fn a_run_on_named_files_compares_nothing() {
    let folder = branch(&[ASKED, ("test_shop.py", TOTAL_TEST)]);
    write(folder.path(), &[("test_shop.py", "import shop\n")]);
    assert_eq!(found(folder.path(), &["test_shop.py"]), [""; 0]);
    assert_eq!(found(folder.path(), &["."]).len(), 1);
}

#[test]
fn a_missing_base_is_mentioned_once_and_fails_only_if_it_was_named() {
    let folder = folder(&[ASKED, ("a.py", "")]);
    git(folder.path(), &["init", "--quiet", "--initial-branch=work"]);
    let output = run(folder.path(), &["."]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "xfmt: `weakened-check` compared nothing, because nothing says where this branch starts. Name a branch or commit with `--base`, such as `--base origin/main`.\n"
    );
    let output = run(folder.path(), &["--base", "nowhere", "."]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("`nowhere`"), "{stderr}");
}
