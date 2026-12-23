use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, findings};

/// Puts statements in a function that returns an error.
fn in_function(body: &str) -> String {
    let imports = ["errors", "fmt", "os", "slices", "strings"];
    let imports = imports.map(|path| format!("import \"{path}\"\n")).concat();
    format!("package a\n\n{imports}\nfunc f(a string, b []int, c chan int) error {{\n{body}\n}}\n")
}

fn fires(rule: &str, bodies: &[&str]) {
    for body in bodies {
        assert_fires("a.go", rule, &[&in_function(body)]);
    }
}

fn silent(rule: &str, bodies: &[&str]) {
    for body in bodies {
        assert_silent("a.go", rule, &[&in_function(body)]);
    }
}

#[test]
fn a_value_that_nothing_reads_is_reported() {
    fires(
        "unread-assignment",
        &[
            "d, err := g(a)\nd, err = h(d)\nif err != nil {\n\treturn err\n}\nreturn d.run()",
            "err := g()\nif a == \"\" {\n\terr = h()\n} else {\n\terr = i()\n}\nreturn err",
            "n := 1\nk(n)\nn = 2\nreturn nil",
            "n := len(a)\nk(n)\nn++\nreturn nil",
            "for {\n\tn := g()\n\tif n > 1 {\n\t\tn = 0\n\t\tcontinue\n\t}\n\tk(n)\n}",
            "err := g()\nif err != nil {\n\tif d, err := h(); err != nil {\n\t\tk(d)\n\t\terr = nil\n\t}\n}\nreturn err",
            "var d int\nselect {\ncase d = <-c:\n}\nd = 2\nreturn k(d)",
        ],
    );
}

#[test]
fn a_value_that_some_path_reads_is_left_alone() {
    silent(
        "unread-assignment",
        &[
            "d, err := g(a)\nif err != nil {\n\treturn err\n}\nd, err = h(d)\nk(d)\nreturn err",
            "last := 0\nfor _, d := range b {\n\tk(last)\n\tlast = d\n}\nreturn nil",
            "last := 0\nfor len(b) > 1 {\n\tif last > 1 {\n\t\tbreak\n\t}\n\tlast = 2\n\tcontinue\n}\nreturn nil",
            "err := g()\nfor len(c) > 0 {\n\terr = h()\n}\nreturn err",
            "d := 1\nfor d = range b {\n}\nreturn k(d)",
            "n := 0\ndefer func() { k(n) }()\nn = 2\nreturn nil",
            "n := 0\nd := &n\nn = 2\nreturn k(d)",
            "n := 0\nif a == \"\" {\n\tn = 2\n}\nreturn k(n)",
            "var n int\nswitch a {\ncase \"b\":\n\tn = 1\n\tfallthrough\ncase \"c\":\n\tk(n)\n}\nreturn nil",
            "n := 1\nagain:\nk(n)\nif len(b) > n {\n\tn = 2\n\tgoto again\n}\nreturn nil",
            "n := 1\nouter:\nfor {\n\tfor range b {\n\t\tn = 2\n\t\tbreak outer\n\t}\n\tif a == \"\" {\n\t\tbreak\n\t}\n}\nreturn k(n)",
            "var d page\nd.size = 2\nreturn nil",
            "_ = a\n_, d := g()\nreturn d",
        ],
    );
    assert_silent(
        "a.go",
        "unread-assignment",
        &[
            "package a\n\nfunc f() (n int, err error) {\n\tn = 2\n\terr = g()\n\treturn\n}\n",
            "package a\n\nfunc f() (n int) {\n\tdefer g()\n\tn = 2\n\tpanic(1)\n}\n",
            "package a\n\nfunc f(_ int) {\n\tvar n, _ = g()\n\tk(n)\n}\n",
        ],
    );
}

#[test]
fn a_break_that_leaves_only_the_select_is_reported() {
    let rule = "ineffective-break";
    fires(
        rule,
        &[
            "for {\n\tselect {\n\tcase <-c:\n\t\tbreak\n\t}\n}",
            "for {\n\tselect {\n\tcase d := <-c:\n\t\tif d > 1 {\n\t\t\tk(d)\n\t\t\tbreak\n\t\t}\n\t}\n}",
            "for _, d := range b {\n\tswitch d {\n\tcase 1:\n\t\tk(d)\n\t\tbreak\n\t}\n}",
        ],
    );
    silent(
        rule,
        &[
            "loop:\nfor {\n\tselect {\n\tcase <-c:\n\t\tbreak loop\n\t}\n}\nreturn nil",
            "for {\n\tselect {\n\tcase d := <-c:\n\t\tif d > 1 {\n\t\t\tbreak\n\t\t}\n\t\tk(d)\n\t}\n}",
            "for _, d := range b {\n\tswitch d {\n\tcase 1:\n\t\tbreak\n\tdefault:\n\t\tk(d)\n\t}\n}",
            "for _, d := range b {\n\tswitch d {\n\tcase 1:\n\t\tfor {\n\t\t\tbreak\n\t\t}\n\t}\n}",
            "select {\ncase <-c:\n\tbreak\n}\nreturn nil",
        ],
    );
}

#[test]
fn a_pure_function_whose_result_is_dropped_is_reported() {
    let rule = "useless-expression";
    fires(
        rule,
        &[
            "strings.TrimSpace(a)",
            "fmt.Sprintf(\"%s\", a)",
            "errors.New(a)",
            "slices.Insert(b, 0, 1)",
            "defer strings.ToUpper(a)",
        ],
    );
    silent(
        rule,
        &[
            "a = strings.TrimSpace(a)",
            "_ = strings.TrimSpace(a)",
            "strings.Map(g, a)",
            "strings.IndexFunc(a, g)",
            "slices.Sort(b)",
            "a.TrimSpace(b)",
        ],
    );
    let source = in_function("strings.Repeat(a, -1)");
    assert_silent("a_test.go", rule, &[&source]);
}

#[test]
fn long_go_functions_take_linear_time() {
    let started = Instant::now();
    let names: String = (0..20_000)
        .map(|n| format!("n{n} := {n}\nk(n{n})\n"))
        .collect();
    let loops = format!("{}n = n + 1\n{}", "for {\n".repeat(150), "}\n".repeat(150));
    let jumps: String = (0..5_000)
        .rev()
        .map(|n| format!("l{n}:\nk(n)\nn = {n}\ngoto l{}\n", n / 2))
        .collect();
    let branches = "if n > 1 {\nn = 2\n} else {\nn = 3\n}\n".repeat(10_000);
    for body in [names, loops, jumps, branches] {
        findings("a.go", &in_function(&format!("n := 1\n{body}")));
    }
    assert!(started.elapsed() < Duration::from_secs(10));
}
