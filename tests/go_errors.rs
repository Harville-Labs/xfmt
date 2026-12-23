#![allow(clippy::unwrap_used)]

mod support;

use std::process::Command;

use self::support::folder;

const MODULE: (&str, &str) = ("go.mod", "module example.com/shop\n\ngo 1.27\n");
const STORE: (&str, &str) = (
    "store/store.go",
    "package store\n\ntype Store struct{ path string }\n\ntype cache struct{}\n\ntype Saver interface {\n\tKeep(name string) (int, error)\n}\n\nfunc (s *Store) save() error { return write(s.path) }\n\nfunc (s *Store) Load() (int, error) {\n\treturn 0, write(s.path)\n}\n\nfunc (s *Store) Close() error { return write(s.path) }\n\nfunc (s *Store) Add(n int) error { return write(s.path) }\n\nfunc (s *Store) Write(b []byte) (int, error) {\n\treturn len(b), nil\n}\n\nfunc (s *Store) mark() error { return write(s.path) }\n\nfunc (c cache) mark() {}\n\nfunc Open(path string) error { return write(path) }\n\nfunc write(path string) error {\n\tif path == \"\" {\n\t\treturn errEmpty\n\t}\n\treturn nil\n}\n",
);

/// Checks some paths of a module with one more file, and returns the lines of that file which drop
/// an error.
fn lines_in(path: &str, source: &str, checked: &str) -> Vec<usize> {
    let folder = folder(&[(".git/HEAD", ""), MODULE, STORE, (path, source)]);
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(["--check", checked])
        .current_dir(folder.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let found = stdout.lines().filter(|line| {
        line.trim_start_matches("./").starts_with(path) && line.contains(" swallowed-error: ")
    });
    let lines = found.map(|line| line.split(':').nth(1).unwrap().parse().unwrap());
    lines.collect()
}

fn dropped(path: &str, source: &str) -> Vec<usize> {
    let found = lines_in(path, source, ".");
    assert_eq!(lines_in(path, source, path), found, "on the file alone");
    found
}

#[test]
fn an_error_of_the_same_package_that_nothing_checks_is_reported() {
    let source = "package store\n\nfunc run(s *Store, k Saver, all []*Store) {\n\ts.save()\n\tdefer s.save()\n\tgo s.save()\n\tall[0].save()\n\ts.Load()\n\tk.Keep(\"a\")\n\twrite(\"a\")\n\tnext := &Store{}\n\tnext.Load()\n}\n";
    assert_eq!(dropped("store/run.go", source), [4, 5, 6, 7, 8, 9, 10, 12]);
    assert_eq!(dropped("store/run_test.go", source), [0; 0]);
}

#[test]
fn an_error_of_another_package_in_the_module_is_reported() {
    let source = "package main\n\nimport \"example.com/shop/store\"\n\nfunc run(s *store.Store) {\n\tstore.Open(\"a\")\n\ts.Load()\n}\n";
    assert_eq!(dropped("shop/run.go", source), [6, 7]);
}

#[test]
fn a_call_that_may_be_something_else_is_left_alone() {
    let source = "package store\n\nfunc run(s *Store, c cache, all []cache, total Amount, write func(string)) error {\n\t_ = s.save()\n\tdefer s.Close()\n\ts.Close()\n\tc.mark()\n\tall[0].mark()\n\ttotal.Add(1)\n\ts.next.Add(1)\n\ts.Write(nil)\n\twrite(\"a\")\n\treturn s.save()\n}\n";
    assert_eq!(dropped("store/run.go", source), [0; 0]);
}
