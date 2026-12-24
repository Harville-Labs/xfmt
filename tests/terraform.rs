#![allow(clippy::unwrap_used)]

mod support;

use std::process::Command;

use self::support::folder;

/// Checks some paths of a folder, and returns the file, the line and the rule of what it finds.
fn check(files: &[(&str, &str)], paths: &[&str]) -> Vec<String> {
    let files: Vec<_> = [(".git/HEAD", "")].iter().chain(files).copied().collect();
    let folder = folder(&files);
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg("--check")
        .args(paths)
        .current_dir(folder.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let rules = ["undefined-name", "redefinition", "unused-variable"];
    let found = stdout.lines().filter_map(|line| {
        let mut parts = line.trim_start_matches("./").split(':');
        let (file, number) = (parts.next()?, parts.next()?);
        let rule = parts.next()?.split(' ').nth(1)?;
        rules
            .contains(&rule)
            .then(|| format!("{file}:{number} {rule}"))
    });
    found.collect()
}

const VARIABLES: (&str, &str) = (
    "a/variables.tf",
    "variable \"region\" {}\n\nvariable \"old\" {}\n\nlocals {\n  name = \"b\"\n  gone = var.region\n}\n",
);

#[test]
fn a_name_that_no_file_of_the_module_sets_is_reported() {
    let main = "resource \"aws_vpc\" \"main\" {\n  a = var.regoin\n  b = local.name\n  c = aws_vpc.other.id\n  d = data.aws_ami.a.id\n  e = \"${module.b.c}\"\n}\n";
    let files = [VARIABLES, ("a/main.tf", main)];
    let missing = [2, 4, 5, 6].map(|line| format!("a/main.tf:{line} undefined-name"));
    assert_eq!(check(&files, &["a/main.tf"]), missing);
    let unused = [3, 7].map(|line| format!("a/variables.tf:{line} unused-variable"));
    assert_eq!(check(&files, &["."]), [&missing[..], &unused[..]].concat());
}

#[test]
fn a_name_that_a_module_sets_twice_is_reported() {
    let twice = (
        "a/z.tf",
        "variable \"region\" {}\n\noutput \"a\" {\n  value = [var.region, var.old, local.name, local.gone]\n}\n",
    );
    assert_eq!(
        check(&[VARIABLES, twice], &["."]),
        ["a/z.tf:1 redefinition"]
    );
    let other = ("b/z.tf", "output \"a\" {\n  value = var.region\n}\n");
    assert_eq!(
        check(&[VARIABLES, other], &["b"]),
        ["b/z.tf:2 undefined-name"]
    );
    let changed = ("a/z_override.tf", twice.1);
    assert_eq!(check(&[VARIABLES, changed], &["."]), [""; 0]);
}

#[test]
fn a_name_that_only_looks_like_an_address_is_left_alone() {
    let main = r#"resource "aws_vpc" "main" {
  a = [for user_name in ["b"] : user_name.id]
  b = { for my_key, my_value in {} : my_key => my_value.id }
  c = "aws_vpc.other"
  d = path.module

  dynamic "load_balancer" {
    for_each = []
    content {
      e = load_balancer.value
    }
  }
  lifecycle {
    ignore_changes = [launch_template.version, var.x]
  }
}

moved {
  from = aws_vpc.old
  to   = aws_vpc.main
}

check "a" {
  data "aws_ami" "b" {}
  assert {
    condition = data.aws_ami.b.id != aws_vpc.main.id
  }
}
"#;
    assert_eq!(check(&[("a/main.tf", main)], &["."]), [""; 0]);
}

#[test]
fn a_module_that_is_not_known_in_full_is_left_alone() {
    let main = ("a/main.tf", "output \"a\" {\n  value = var.b\n}\n");
    assert_eq!(check(&[main], &["."]).len(), 1);
    for other in ["a/b.tf.json", "a/b.tofu"] {
        assert_eq!(check(&[main, (other, "{}\n")], &["."]), [""; 0], "{other}");
    }
    let broken = ("a/b.tf", "variable \"b\" {\n");
    assert_eq!(check(&[main, broken], &["."]), [""; 0]);
}
