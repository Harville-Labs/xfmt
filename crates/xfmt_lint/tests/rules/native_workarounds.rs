use crate::support::{assert_fires, assert_silent};

#[test]
fn a_rust_attribute_that_silences_a_mistake() {
    assert_fires(
        "a.rs",
        "suppression",
        &[
            "#[allow(dead_code)]\nfn a() {}\n",
            "#![allow(warnings)]\nfn a() {}\n",
            "#[expect(unused_must_use)]\nfn a() {}\n",
            "fn a() {\n    #[allow(unused_variables, clippy::too_many_arguments)]\n    let a = 1;\n}\n",
        ],
    );
}

#[test]
fn a_rust_attribute_with_a_reason_or_about_style() {
    assert_silent(
        "a.rs",
        "suppression",
        &[
            "#[allow(dead_code, reason = \"only Windows uses it\")]\nfn a() {}\n",
            "#[allow(clippy::too_many_arguments)]\nfn a() {}\n",
            "#[allow(dead_code)]\nfn a() {}\n\n#[cfg(unix)]\nfn b() {}\n",
            "#[cfg(test)]\nmod tests {\n    #[allow(dead_code)]\n    fn a() {}\n}\n",
            "#![allow(non_camel_case_types)]\n#![allow(dead_code)]\npub type a = u8;\n",
            "#![allow(clippy::all)]\nextern \"C\" {\n    fn a();\n}\n",
            "#![allow(warnings)]\n// Copied from another crate.\nfn a() {}\n",
            "#[allow(dead_code)]\nmod a {\n    include!(\"b.rs\");\n}\n",
            "trait A {\n    #[allow(unused_variables)]\n    fn a(&self, b: u8) {}\n}\n",
            "#[allow(unused_must_use)]\nimpl Drop for A {\n    fn drop(&mut self) {}\n}\n",
        ],
    );
    let test = "#[allow(dead_code)]\nfn a() {}\n";
    assert_silent("tests/a.rs", "suppression", &[test]);
}

#[test]
fn a_pragma_that_is_never_taken_back() {
    let pragma = "#pragma GCC diagnostic ignored \"-Wconversion\"\n";
    assert_fires("a.c", "suppression", &[pragma]);
    let within =
        format!("#pragma GCC diagnostic push\n{pragma}int a;\n#pragma GCC diagnostic pop\n");
    let dialect = "#pragma GCC diagnostic ignored \"-Wpedantic\"\n";
    assert_silent("a.c", "suppression", &[&within, dialect]);
}

#[test]
fn code_that_is_switched_off() {
    let rule = "constant-condition";
    assert_fires(
        "a.rs",
        rule,
        &["fn a() {\n    if false {\n        b();\n    }\n}\n"],
    );
    assert_fires(
        "a.c",
        rule,
        &[
            "void a(void) {\n  if (0) {\n    b();\n  }\n}\n",
            "#if 0\nint a;\n#endif\n",
        ],
    );
    assert_fires(
        "a.go",
        rule,
        &["package a\n\nfunc a() {\n\tif false {\n\t\tb()\n\t}\n}\n"],
    );
    assert_fires(
        "a.swift",
        rule,
        &[
            "func a() {\n  if false {\n    b()\n  }\n}\n",
            "#if false\n  let a = 1\n#endif\n",
        ],
    );
}

#[test]
fn code_that_only_looks_switched_off() {
    let rule = "constant-condition";
    assert_silent(
        "a.rs",
        rule,
        &[
            "fn a() {\n    if false {\n        b()\n    } else {\n        c()\n    }\n}\n",
            "#[test]\nfn a() {\n    if false {\n        b();\n    }\n}\n",
            "fn a() {\n    if is_false {\n        b();\n    }\n}\n",
        ],
    );
    assert_silent(
        "a.c",
        rule,
        &[
            "void a(void) {\n  if (0) {\n  retry:\n    b();\n  }\n}\n",
            "#if 0 /* only for the documentation */\nint a;\n#endif\n",
            "#if 0\n#define A 1\n#endif\n",
        ],
    );
    let test = "package a\n\nfunc a() {\n\tif false {\n\t\tb()\n\t}\n}\n";
    assert_silent("a_test.go", rule, &[test]);
}

#[test]
fn code_that_asks_whether_a_test_runs_it() {
    let rule = "test-only-branch";
    let rust = "fn a() {\n    if cfg!(test) {\n        b();\n    }\n}\n";
    let go = "package a\n\nimport \"testing\"\n\nfunc a() {\n\tif testing.Testing() {\n\t\tb()\n\t}\n}\n";
    let flag = "package a\n\nimport \"flag\"\n\nvar inTest = flag.Lookup(\"test.v\") != nil\n";
    let swift = "let isTest = environment[\"XCTestConfigurationFilePath\"] != nil\n";
    assert_fires("a.rs", rule, &[rust]);
    assert_fires("a.go", rule, &[go, flag]);
    assert_fires("a.swift", rule, &[swift]);
    assert_silent("tests/a.rs", rule, &[rust]);
    assert_silent("testenv/a.go", rule, &[go]);
    assert_silent("Tests/a.swift", rule, &[swift]);
    assert_silent(
        "a.rs",
        rule,
        &[
            "fn a() {\n    if cfg!(windows) {\n        b();\n    }\n}\n",
            "fn a() {\n    if cfg!(test) {\n        assert!(b());\n    }\n}\n",
            "#[cfg(test)]\nmod tests {}\n",
        ],
    );
}

fn rust_test(name: &str, body: &str) -> String {
    format!("#[test]\nfn {name}() {{\n    start();\n{body}}}\n")
}

#[test]
fn a_rust_test_that_sleeps_before_it_checks() {
    let sleep = "    thread::sleep(Duration::from_millis(50));\n";
    let rule = "fixed-wait";
    let broken = rust_test("saves", &format!("{sleep}    assert_eq!(saved(), 1);\n"));
    let reads = rust_test(
        "saves",
        &format!("{sleep}    let a = saved();\n    assert!(a);\n"),
    );
    assert_fires("a.rs", rule, &[&broken, &reads]);
    for (name, body) in [
        ("expires", format!("{sleep}    assert_eq!(saved(), 1);\n")),
        ("saves", format!("{sleep}    assert!(saved().is_none());\n")),
        (
            "saves",
            format!("{sleep}    stop();\n    assert_eq!(saved(), 1);\n"),
        ),
        (
            "saves",
            format!("    cancel();\n{sleep}    assert_eq!(saved(), 1);\n"),
        ),
        (
            "a_reader_that_stops_is_no_longer_served",
            format!("{sleep}    assert_eq!(saved(), 1);\n"),
        ),
        (
            "saves",
            "    thread::sleep(Duration::from_millis(2));\n    assert_eq!(saved(), 1);\n"
                .to_owned(),
        ),
    ] {
        assert_silent("a.rs", rule, &[&rust_test(name, &body)]);
    }
}

#[test]
fn a_go_test_that_sleeps_before_it_checks() {
    let test = |name: &str, body: &str| {
        format!(
            "package a\n\nimport (\n\t\"testing\"\n\t\"time\"\n)\n\nfunc {name}(t *testing.T) {{\n\tstart()\n\ttime.Sleep(50 * time.Millisecond)\n{body}}}\n"
        )
    };
    let check = "\tif saved() != 1 {\n\t\tt.Fatal(\"not saved\")\n\t}\n";
    let rule = "fixed-wait";
    let library = "\tassert.Equal(t, 1, saved())\n";
    assert_fires(
        "a_test.go",
        rule,
        &[&test("TestSaves", check), &test("TestSaves", library)],
    );
    let too_much = "\tif saved() > 0 {\n\t\tt.Fatal(\"saved\")\n\t}\n";
    let absence = "\tassert.Empty(t, saved())\n";
    let received = "\ta := <-results\n\tassert.Equal(t, 1, a)\n";
    for body in [too_much, absence, received] {
        assert_silent("a_test.go", rule, &[&test("TestSaves", body)]);
    }
    for name in ["TestExpires", "TestDoesNotSaveTwice", "TestLeavesTheRest"] {
        assert_silent("a_test.go", rule, &[&test(name, check)]);
    }
}

#[test]
fn a_swift_test_that_sleeps_before_it_checks() {
    let test = |body: &str| {
        format!(
            "final class A: XCTestCase {{\n  func testSaves() async throws {{\n    start()\n    try await Task.sleep(for: .seconds(1))\n{body}  }}\n}}\n"
        )
    };
    let rule = "fixed-wait";
    assert_fires(
        "Tests/A.swift",
        rule,
        &[&test("    XCTAssertEqual(saved, 1)\n")],
    );
    for body in [
        "    XCTAssertNil(saved)\n",
        "    XCTAssertEqual(saved, 0, \"nothing yet\")\n",
        "    stop()\n    XCTAssertEqual(saved, 1)\n",
    ] {
        assert_silent("Tests/A.swift", rule, &[&test(body)]);
    }
    let once = test("    XCTAssertEqual(saved, 1)\n").replace("testSaves", "testSavesOnce");
    assert_silent("Tests/A.swift", rule, &[&once]);
}
