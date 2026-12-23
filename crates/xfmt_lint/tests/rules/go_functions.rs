use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, findings};

fn test(body: &str) -> String {
    format!("package a\n\nimport \"testing\"\n\nfunc TestExport(t *testing.T) {{\n{body}\n}}\n")
}

#[test]
fn a_test_that_checks_nothing_is_reported() {
    let rule = "missing-assertion";
    for body in [
        "\tExport(rows)",
        "\tt.Parallel()\n\tpage := Export(rows)\n\tt.Log(page)",
        "\tt.Run(\"rows\", func(t *testing.T) {\n\t\tExport(rows)\n\t})",
        "\tfor _, test := range tests {\n\t\tt.Run(test.name, func(t *testing.T) {\n\t\t\tExport(test.rows)\n\t\t})\n\t}",
    ] {
        let source = test(body).replace("_, test", "i, test");
        assert_fires("a_test.go", rule, &[&source]);
        assert_silent("a.go", rule, &[&source]);
        assert_silent("testdata/a_test.go", rule, &[&source]);
    }
}

#[test]
fn a_test_that_may_fail_is_left_alone() {
    let rule = "missing-assertion";
    for body in [
        "\tif Export(rows) != 1 {\n\t\tt.Error(\"a\")\n\t}",
        "\tif err := Export(rows); err != nil {\n\t\tt.Fatalf(\"a: %v\", err)\n\t}",
        "\trequire.NoError(t, Export(rows))",
        "\tassert.Equal(1, Export(rows))",
        "\trun(t, rows)",
        "\tis := is.New(t)\n\tis.True(Export(rows))",
        "\tt.Run(\"rows\", exportRows)",
        "\tfor i, test := range tests {\n\t\tt.Run(test.name, func(t *testing.T) {\n\t\t\tif Export(test.rows) != test.want {\n\t\t\t\tt.Errorf(\"a\")\n\t\t\t}\n\t\t})\n\t}",
        "\tt.Cleanup(func() {\n\t\tt.Error(\"a\")\n\t})",
        "\tif diff := cmp.Diff(want, Export(rows)); diff != \"\" {\n\t\tpanic(diff)\n\t}",
        "\tdone := make(chan bool)\n\tgo Export(done)\n\t<-done",
        "\tvar _ Page = Export(rows)",
        "\t// This used to panic.\n\tExport(rows)",
        "",
    ] {
        assert_silent("a_test.go", rule, &[&test(body)]);
    }
    let helper = "\nfunc run(rows []int) {\n\tif len(rows) > 1 {\n\t\tpanic(\"a\")\n\t}\n}\n";
    assert_silent("a_test.go", rule, &[&(test("\trun(rows)") + helper)]);
    let named = test("\tExport(rows)").replace("TestExport", "TestExportDoesNotPanic");
    assert_silent("a_test.go", rule, &[&named]);
}

#[test]
fn a_function_with_too_many_parameters_is_reported() {
    let rule = "parameter-count";
    let seven = "package a\n\nfunc (p *Page) f(a, b, c int, d, e string, g bool, h ...int) {\n}\n";
    let eight = seven.replace("h ...int", "h, i int");
    assert_silent("a.go", rule, &[seven]);
    assert_fires("a.go", rule, &[&eight]);
    assert_silent("a_test.go", rule, &[&eight]);
}

#[test]
fn a_long_go_function_is_reported_by_its_statements() {
    let rule = "function-length";
    let with =
        |line: &str, count: usize| format!("package a\n\nfunc f() {{\n{}}}\n", line.repeat(count));
    assert_silent("a.go", rule, &[&with("\tg()\n", 100)]);
    assert_fires("a.go", rule, &[&with("\tg()\n", 101)]);
    assert_silent("a_test.go", rule, &[&with("\tg()\n", 101)]);
    let values = format!("\ta := []int{{\n{}\t}}\n", "\t\t1,\n".repeat(300));
    assert_silent("a.go", rule, &[&with(&values, 1)]);
    assert_silent("a.go", rule, &[&with("\tif a {\n\t\tg()\n\t}\n\n", 50)]);
    assert_fires("a.go", rule, &[&with("\tif a {\n\t\tg()\n\t}\n\n", 51)]);
}

#[test]
fn large_go_files_take_linear_time() {
    let started = Instant::now();
    let nested = format!(
        "package a\n\nfunc TestA(t *testing.T) {{\n{}{}}}\n",
        "t.Run(a, func(t *testing.T) {\n".repeat(200),
        "})\n".repeat(200)
    );
    let runs = test(&("\tt.Run(a)\n".repeat(20_000) + "\tg(a, func() {})\n"));
    let tests = "func TestA(t *testing.T) {\n\tf()\n}\n".repeat(20_000);
    for source in [nested, runs, format!("package a\n\n{tests}")] {
        findings("a_test.go", &source);
        findings("a.go", &source);
    }
    assert!(started.elapsed() < Duration::from_secs(10));
}
