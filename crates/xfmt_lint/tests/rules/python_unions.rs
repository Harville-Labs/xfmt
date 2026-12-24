use crate::support::{findings, findings_of};
use xfmt_lint::{Linter, apply};

const RULE: &str = "old-union";
const IMPORT: &str = "from typing import List, Optional, Union\n";

fn rewritten(requires: &str, source: &str) -> (usize, String) {
    let folder = tempfile::tempdir().unwrap();
    let settings = format!("[project]\nrequires-python = \"{requires}\"\n");
    std::fs::write(folder.path().join("pyproject.toml"), settings).unwrap();
    let mut linter = Linter::of_folder(folder.path());
    let mut found = findings_of(&mut linter, "a.py", source);
    found.retain(|finding| finding.rule.name() == RULE);
    let text = apply(source.as_bytes(), &found);
    let text = text.map_or_else(
        || source.to_owned(),
        |text| String::from_utf8(text).unwrap(),
    );
    (found.len(), text)
}

fn assert_becomes(old: &str, new: &str) {
    let (_, text) = rewritten(">=3.10", &format!("{IMPORT}{old}"));
    assert_eq!(text, format!("{IMPORT}{new}"));
}

fn assert_stays(requires: &str, source: &str) {
    assert_eq!(rewritten(requires, source), (0, source.to_owned()));
}

#[test]
fn a_union_is_written_with_bars() {
    for (old, new) in [
        ("a: Optional[int] = None\n", "a: int | None = None\n"),
        ("a: Union[int, a.B]\n", "a: int | a.B\n"),
        (
            "a: Union[\n    int,\n    str,\n] = 1\n",
            "a: int | str = 1\n",
        ),
        ("a: Optional[Union[int, str]]\n", "a: int | str | None\n"),
        (
            "a: List[Optional[List[\"A\"]]]\n",
            "a: List[List[\"A\"] | None]\n",
        ),
        ("a: Union[int]\n", "a: int\n"),
        (
            "def f(a: Optional[int], *b: Union[A, None]) -> Optional[str]: ...\n",
            "def f(a: int | None, *b: A | None) -> str | None: ...\n",
        ),
    ] {
        assert_becomes(old, new);
    }
}

#[test]
fn a_type_without_bars_stays() {
    for source in [
        "a: Optional[\"A\"]\n",
        "a: Union[\"A\", int]\n",
        "a: \"Optional[A]\"\n",
        "a = Optional[int]\n",
        "a: TypeAlias = Optional[int]\n",
        "a = cast(Optional[int], b)\n",
        "a: Optional[callable]\n",
        "a: Optional[threading.Lock]\n",
        "a: Optional[f(b)]\n",
        "a: Annotated[int, f(Optional[int])]\n",
        "a: Optional[None]\n",
        "Name = \"A\"\na: Optional[Name]\n",
        "import multiprocessing\n\na: Optional[multiprocessing.Queue]\n",
    ] {
        assert_stays(">=3.10", &format!("{IMPORT}{source}"));
    }
    assert_stays(">=3.10", "from a import Optional\n\nb: Optional[int]\n");
}

#[test]
fn a_union_in_a_module_member_is_found() {
    for (old, new) in [
        (
            "import typing\n\na: typing.Optional[int]\n",
            "import typing\n\na: int | None\n",
        ),
        (
            "import typing as t\n\na: t.Union[int, str]\n",
            "import typing as t\n\na: int | str\n",
        ),
    ] {
        assert_eq!(rewritten(">=3.12", old), (1, new.to_owned()));
    }
}

#[test]
fn a_union_needs_a_python_that_has_bars() {
    let source = "from typing import Optional\n\na: Optional[int]\n";
    assert_stays(">=3.9", source);
    let lazy = format!("from __future__ import annotations\n{source}");
    assert_eq!(rewritten(">=3.9", &lazy).0, 1);
    assert_stays(">=3.9", &format!("{lazy}\nimport pydantic\n"));
    let found = findings("a.pyi", source);
    assert!(found.iter().any(|finding| finding.rule.name() == RULE));
}

#[test]
fn a_comment_in_a_union_is_never_lost() {
    let source =
        "from typing import Union\n\na: Union[\n    int,  # https://a.b/issues/1\n    str,\n]\n";
    assert_eq!(rewritten(">=3.10", source), (1, source.to_owned()));
}
