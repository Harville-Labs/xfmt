use crate::support::{assert_fires, assert_only, assert_silent, findings, findings_of, lint};
use xfmt_lint::Linter;

const PROCESS: &str = "unchecked-process";
const CAUSE: &str = "lost-cause";
const BROAD: &str = "broad-catch";
const EXTRACT: &str = "unsafe-extract";
const ASSERT: &str = "unsafe-assert";
const CACHED: &str = "cached-method";
const ZIP: &str = "loose-zip";
const TYPES: &str = "missing-types";

#[test]
fn a_process_that_fails_is_noticed() {
    assert_only(
        "a.py",
        PROCESS,
        2,
        "import subprocess\nsubprocess.run([\"ls\"], cwd=a)\n",
        "import subprocess\nsubprocess.run([\"ls\"], cwd=a, check=True)\n",
    );
    assert_fires(
        "a.py",
        PROCESS,
        &[
            "subprocess.call([\"ls\"])\n",
            "from subprocess import run\n\nrun([\"ls\"])\n",
            "a = subprocess.run([\"ls\"], capture_output=True).stdout\n",
            "def f():\n    a = subprocess.run([\"ls\"])\n    return a.stdout\n",
            "def f():\n    a = subprocess.run([\"ls\"])\n    print(a.stderr)\n\n\ndef g(a):\n    return a\n",
            "a = subprocess.run([\"ls\"])\nprint(a.stdout)\na = subprocess.run([\"b\"])\nprint(a.returncode)\n",
            "if a: subprocess.run([\"ls\"])\n",
        ],
    );
    assert_silent(
        "a.py",
        PROCESS,
        &[
            "subprocess.run([\"ls\"], check=False)\n",
            "subprocess.run([\"ls\"], **options)\n",
            "a = subprocess.call([\"ls\"])\n",
            "_ = subprocess.run([\"ls\"])\n",
            "sys.exit(subprocess.call([\"ls\"]))\n",
            "a = subprocess.run([\"ls\"]).returncode\n",
            "def f():\n    return subprocess.run([\"ls\"])\n",
            "def f():\n    a = subprocess.run([\"ls\"])\n    if a.returncode:\n        print(a.stdout)\n",
            "def f():\n    a = subprocess.run([\"ls\"])\n    show(a)\n",
            "run([\"ls\"])\n",
        ],
    );
}

#[test]
fn an_error_keeps_the_one_that_caused_it() {
    assert_only(
        "a.py",
        CAUSE,
        4,
        "try:\n    f()\nexcept KeyError as error:\n    raise ValueError(str(error))\n",
        "try:\n    f()\nexcept KeyError as error:\n    raise ValueError(str(error)) from error\n",
    );
    let handler = |body: &str| format!("try:\n    f()\nexcept KeyError as error:\n    {body}\n");
    for body in [
        "raise ValueError",
        "raise errors.Missing(a, b)",
        "if a:\n        raise ValueError(a)",
        "try:\n        g()\n    finally:\n        raise ValueError(a)",
    ] {
        assert_fires("a.py", CAUSE, &[&handler(body)]);
    }
    for body in [
        "raise",
        "raise error",
        "raise error.with_traceback(None)",
        "raise ValueError(a) from None",
        "raise SystemExit(1)",
        "raise typer.Exit(1)",
        "last = error\n    raise last",
        "def g():\n        raise ValueError(a)",
    ] {
        assert_silent("a.py", CAUSE, &[&handler(body)]);
    }
    let after = "try:\n    f()\nexcept KeyError:\n    a = 1\nelse:\n    raise ValueError(a)\n";
    assert_silent("a.py", CAUSE, &[after, "raise ValueError(a)\n"]);
}

#[test]
fn a_handler_names_the_errors_it_expects() {
    let handler = |types: &str, body: &str| format!("try:\n    f()\nexcept {types}:\n    {body}\n");
    for types in [
        "Exception",
        "BaseException as error",
        "(KeyError, Exception)",
    ] {
        assert_only(
            "a.py",
            BROAD,
            3,
            &handler(types, "log.exception(a)"),
            &handler(types, "log.exception(a)\n    raise"),
        );
    }
    for body in [
        "raise ValueError(a) from None",
        "sys.exit(1)",
        "future.set_exception(a)",
        "pytest.fail(a)",
        "if a:\n        raise\n    g()",
    ] {
        assert_silent("a.py", BROAD, &[&handler("Exception", body)]);
    }
    let nested = "def g():\n        raise ValueError(a)\n    h(g)";
    assert_fires("a.py", BROAD, &[&handler("Exception", nested)]);
    assert_silent("a.py", BROAD, &[&handler("errors.Exception", "log(a)")]);
}

#[test]
fn a_hidden_error_is_reported_once() {
    let found = lint("a.py", "try:\n    f()\nexcept Exception:\n    pass\n");
    assert_eq!(found, [("swallowed-error", 3)]);
}

#[test]
fn a_loop_that_serves_forever_survives_any_error_that_it_logs() {
    let source = |head: &str, log: &str| {
        format!("{head}\n    try:\n        f()\n    except Exception:\n        {log}\n")
    };
    let log = "log.exception(\"failed\")";
    assert_silent(
        "a.py",
        BROAD,
        &[
            &source("while True:", log),
            &source("while not stop.is_set():", log),
            &source("while True:", "log.warning(\"a\", exc_info=True)"),
        ],
    );
    assert_fires(
        "a.py",
        BROAD,
        &[
            &source("while True:", "log.warning(\"failed\")"),
            &source("while a < 3:", log),
            &source("for a in b:", log),
        ],
    );
}

#[test]
fn an_archive_stays_in_its_folder() {
    assert_only(
        "a.py",
        EXTRACT,
        4,
        "import tarfile\n\nwith tarfile.open(a) as b:\n    b.extractall(c)\n",
        "import tarfile\n\nwith tarfile.open(a) as b:\n    b.extractall(c, filter=\"data\")\n",
    );
    assert_fires(
        "a.py",
        EXTRACT,
        &[
            "import tarfile\ntarfile.open(a).extractall(c)\n",
            "import tarfile\nb = tarfile.open(a)\nb.extract(c, d)\n",
            "import tarfile\n\n\ndef f(b: tarfile.TarFile):\n    b.extractall()\n",
        ],
    );
    assert_silent(
        "a.py",
        EXTRACT,
        &[
            "import tarfile\nimport zipfile\n\nwith zipfile.ZipFile(a) as b:\n    b.extractall(c)\n",
            "import tarfile\nparser.extract(a)\n",
            "tar.extractall(a)\n",
            "import tarfile\n\nif hasattr(tarfile, \"data_filter\"):\n    pass\ntar.extractall(a)\n",
        ],
    );
}

#[test]
fn a_check_that_matters_is_no_assert() {
    assert_only(
        "a.py",
        ASSERT,
        1,
        "assert a > 1\n",
        "if a <= 1:\n    raise ValueError(a)\n",
    );
    for (source, better) in [
        (
            "assert a.b is not None\n",
            "`if a.b is None: raise ValueError(...)`, which type checkers",
        ),
        (
            "assert isinstance(a, B), a\n",
            "`if not isinstance(a, B): raise TypeError(...)`",
        ),
        ("assert False\n", "`raise AssertionError(...)`"),
        (
            "assert a is not None and b is not None\n",
            "`if not ...: raise ValueError(...)`",
        ),
    ] {
        let found = findings("a.py", source);
        let finding = found.iter().find(|it| it.rule.name() == ASSERT).unwrap();
        assert!(finding.message.contains(better), "{}", finding.message);
    }
    assert_silent("tests/a.py", ASSERT, &["assert a > 1\n"]);
    assert_silent("a.py", ASSERT, &["def test_a():\n    assert a > 1\n"]);
}

#[test]
fn a_method_keeps_no_cache_of_its_objects() {
    let class = |head: &str, method: &str| {
        format!("import functools\nfrom functools import cache, lru_cache\n\n\n{head}\n{method}\n")
    };
    for decorator in [
        "functools.lru_cache",
        "functools.cache",
        "lru_cache(maxsize=8)",
        "cache",
    ] {
        let method =
            |first: &str| format!("    @{decorator}\n    def f({first}):\n        return 1");
        let broken = class("class A:", &method("self, a"));
        assert_fires("a.py", CACHED, &[&broken]);
        let as_function = format!(
            "import functools\nfrom functools import cache, lru_cache\n\n\n@{decorator}\ndef f(self):\n    return 1\n"
        );
        assert_silent(
            "a.py",
            CACHED,
            &[
                &class("class A(Enum):", &method("self")),
                &class("class A:", &format!("    @staticmethod\n{}", method("a"))),
                &class("class A:", &format!("    @classmethod\n{}", method("cls"))),
                &as_function,
            ],
        );
    }
    assert_silent(
        "a.py",
        CACHED,
        &["class A:\n    @cache\n    def f(self):\n        return 1\n"],
    );
}

#[test]
fn zip_says_what_happens_to_the_rest() {
    assert_only(
        "a.py",
        ZIP,
        1,
        "a = zip(b, c)\n",
        "a = zip(b, c, strict=True)\n",
    );
    assert_silent(
        "a.py",
        ZIP,
        &[
            "a = zip(b, c, strict=False)\n",
            "a = zip(*b)\n",
            "a = zip(b, itertools.count())\n",
            "a = zip(b, c, **d)\n",
            "a = zip(b)\n",
            "a = b.zip(c, d)\n",
        ],
    );
    let found = findings("a.py", "a = zip(b.c, b.c[1:])\n");
    assert!(
        found[0].message.contains("pairwise"),
        "{}",
        found[0].message
    );
}

#[test]
fn rules_know_the_oldest_python_of_a_project() {
    let zip = "a = zip(b, c)\n";
    let tar = "import tarfile\n\ntarfile.open(a).extractall(b)\n";
    for (project, fires) in [
        ("requires-python = \">=3.9\"\n", [false, true]),
        ("requires-python = \">=3.10,<4\"\n", [true, true]),
        ("requires-python = \">=3.14\"\n", [true, false]),
        ("name = \"a\"\n", [true, true]),
        ("python = \"^3.9\"\n", [false, true]),
    ] {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("pyproject.toml"), project).unwrap();
        for ((source, rule), fires) in [(zip, ZIP), (tar, EXTRACT)].into_iter().zip(fires) {
            let mut linter = Linter::of_folder(folder.path());
            let found = findings_of(&mut linter, "a.py", source);
            let has_rule = found.iter().any(|finding| finding.rule.name() == rule);
            assert_eq!(has_rule, fires, "{project}{source}");
        }
    }
    let script = "# /// script\n# requires-python = \">=3.9\"\n# ///\na = zip(b, c)\n";
    assert_silent("a.py", ZIP, &[script]);
}

#[test]
fn functions_need_types_when_asked_for() {
    let missing = |path: &str, source: &str| -> Vec<String> {
        let mut linter = Linter::default();
        linter.requires_types = true;
        let found = findings_of(&mut linter, path, source).into_iter();
        found
            .filter(|finding| finding.rule.name() == TYPES)
            .map(|finding| finding.message.into_owned())
            .collect()
    };
    for (source, names) in [
        (
            "def f(a, b: int, *c, d=1) -> int:\n    return a\n",
            "`a`, `c`, `d`.",
        ),
        ("def f():\n    return 1\n", "what it returns."),
        ("def f():\n    yield 1\n", "what it returns."),
        ("class A:\n    def f(self, a): ...\n", "`a`."),
        (
            "def f(a, b, c, d, e, g): ...\n",
            "`a`, `b`, `c`, `d`, 2 more.",
        ),
    ] {
        let found = missing("a.py", source);
        assert_eq!(found.len(), 1, "{source}");
        assert!(found[0].contains(&format!("for: {names}")), "{}", found[0]);
    }
    for source in [
        "def f(a: int, *, b: str = \"\") -> int:\n    return a\n",
        "def f():\n    print(1)\n",
        "def f():\n    if a:\n        return\n    return None\n",
        "class A:\n    def f(self): ...\n",
        "def f() -> int:\n    def g() -> int:\n        return 1\n\n    return g()\n",
        "def f():\n    def g() -> int:\n        return 1\n\n    print(g)\n",
        "a = lambda b: b\n",
    ] {
        assert_eq!(missing("a.py", source), [""; 0], "{source}");
    }
    assert_eq!(missing("tests/test_a.py", "def f(a): ...\n"), [""; 0]);
    assert_silent("a.py", TYPES, &["def f(a):\n    return a\n"]);
}
