#![allow(clippy::unwrap_used)]

mod support;

use std::process::Command;

use self::support::folder;

fn printed(source: &str, arguments: &[&str]) -> String {
    let folder = folder(&[("a.py", source)]);
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(["--check", "a.py"])
        .args(arguments)
        .current_dir(folder.path())
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap()
}

const COMMENTED: &str = "a = 1\ntotal = a  # why\n";

#[test]
fn a_pipe_gets_one_line_for_each_finding_and_nothing_for_clean_code() {
    let found = printed(COMMENTED, &[]);
    assert!(found.starts_with("a.py:2:12 comment: "), "{found}");
    assert_eq!(found.lines().count(), 1);
    assert_eq!(found, printed(COMMENTED, &["--output", "plain"]));
    assert_eq!(printed("a = 1\n", &[]), "");
}

#[test]
fn people_see_the_code_and_the_number_of_findings() {
    let found = printed(COMMENTED, &["--output", "human"]);
    let expected = "\
 --> a.py:2:12
  |
2 | total = a  # why
  |            ^

xfmt has 1 finding in 1 file.
";
    assert!(found.starts_with("comment: "), "{found}");
    assert!(found.ends_with(expected), "{found}");
    let clean = printed("a = 1\n", &["--output", "human"]);
    assert_eq!(clean, "xfmt found nothing to fix.\n");
}

#[test]
fn an_unformatted_file_has_no_single_place_to_show() {
    let found = printed("a = {  1 }\n", &["--output", "human"]);
    assert!(found.contains("--> a.py:1\n"), "{found}");
    assert!(!found.contains('^'), "{found}");
}
