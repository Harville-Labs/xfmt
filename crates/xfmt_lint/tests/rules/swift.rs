use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, findings, lint};

const FILE: &str = "Sources/App/Store.swift";
const TEST: &str = "Tests/AppTests/StoreTests.swift";

/// Puts statements in a function that returns nothing.
fn in_function(body: &str) -> String {
    format!("func f() async throws {{\n{body}\n}}\n")
}

fn fires(rule: &str, bodies: &[&str]) {
    for body in bodies {
        assert_fires(FILE, rule, &[&in_function(body)]);
    }
}

fn silent(rule: &str, bodies: &[&str]) {
    for body in bodies {
        assert_silent(FILE, rule, &[&in_function(body)]);
    }
}

/// Puts statements in a test of XCTest.
fn in_test(name: &str, body: &str) -> String {
    format!("import XCTest\n\nfinal class A: XCTestCase {{\nfunc {name}() {{\n{body}\n}}\n}}\n")
}

#[test]
fn operators_that_crash_are_reported_outside_tests() {
    let rule = "unwrap";
    let crashes = [
        "g(a!)",
        "a.b!.c()",
        "let x = try! load(a)",
        "let x = a as! B",
        "let u = URL(string: a)!",
        "let u = URL(string: \"https://\\(a)\")!",
    ];
    fires(rule, &crashes);
    silent(
        rule,
        &[
            "let u = URL(string: \"https://example.com\")!",
            "let r = try! NSRegularExpression(pattern: \"a+\", options: [.anchorsMatchLines])",
            "let d = a.data(using: .utf8)!",
            "read(buffer.baseAddress!)",
            "let cell = table.dequeueReusableCell(withIdentifier: a, for: b) as! Cell",
            "let key = item as! SecKey",
            "let x = a as? B",
            "if a != b {\ng()\n}",
        ],
    );
    for body in crashes {
        assert_silent(TEST, rule, &[&in_function(body)]);
    }
    assert_silent(FILE, rule, &["#Preview {\n  Row(item: items.first!)\n}\n"]);
}

#[test]
fn dropped_errors_are_reported() {
    let rule = "swallowed-error";
    fires(
        rule,
        &[
            "do {\ntry g()\n} catch {}",
            "do {\ntry g()\n} catch let error {}",
            "try? save(a)\nh()",
            "Task {\ntry? save(a)\n}",
            "if a {\ntry? save(a)\n}",
            "Task {\ntry await g()\n}\nh()",
            "Task {\nlet a = try await g()\nh(a)\n}",
            "Task {\ndo {\ntry await g()\n} catch A.b {\nh()\n}\n}",
        ],
    );
    silent(
        rule,
        &[
            "do {\ntry g()\n} catch {\nh(error)\n}",
            "do {\ntry g()\n} catch A.missing {}",
            "_ = try? save(a)",
            "let b = try? load(a)",
            "try? await Task.sleep(for: .seconds(1))",
            "try? FileManager.default.removeItem(at: a)",
            "try? move(a, b)\nthrow error",
            "let b = a.map { try? load($0) }",
            "let b = Task { try? load(a) }",
            "return await Task.detached {\ntry? load(a)\n}.value",
            "Task {\ndo {\ntry await g()\n} catch let error {\nh(error)\n}\n}",
            "Task {\ntry await Task.sleep(for: .seconds(1))\nh()\n}",
            "let task = Task {\ntry await g()\n}",
            "Task {\nlet a = try? await g()\nh(a)\n}",
        ],
    );
    assert_silent(
        FILE,
        rule,
        &[
            "func a() -> Int? {\n  try? load()\n}\n",
            "func a() -> Task<Int?, Never> {\n  Task { try? load() }\n}\n",
        ],
    );
}

#[test]
fn empty_answers_after_a_logged_error_are_reported() {
    let rule = "hidden-failure";
    let handler = |body: &str| {
        format!("func a() -> [Int] {{\ndo {{\nreturn try g()\n}} catch {{\n{body}\n}}\n}}\n")
    };
    assert_fires(FILE, rule, &[&handler("logger.error(\"no\")\nreturn []")]);
    for body in [
        "logger.error(\"no\")\nreturn known",
        "count += 1\nreturn []",
    ] {
        assert_silent(FILE, rule, &[&handler(body)]);
    }
}

#[test]
fn conditions_that_say_the_same_are_reported() {
    fires("same-operands", &["g(a.b == a.b)", "if a && a {\ng()\n}"]);
    silent(
        "same-operands",
        &["g(a == a)", "g(a() == a())", "g(1 - 1)", "g(a.b == b.b)"],
    );
    fires(
        "duplicate-case",
        &[
            "if a {\ng()\n} else if b {\nh()\n} else if a {\ni()\n}",
            "switch a {\ncase \"b\": g()\ncase \"c\", \"b\": h()\ndefault: i()\n}",
        ],
    );
    silent(
        "duplicate-case",
        &[
            "if a() {\ng()\n} else if a() {\nh()\n}",
            "switch a {\ncase .b where c: g()\ncase .b: h()\n}",
        ],
    );
    fires(
        "identical-branches",
        &["if a {\ng()\n} else {\ng()\n}", "let x = a ? b : b"],
    );
    silent("identical-branches", &["if a {\ng()\n} else {\nh()\n}"]);
    fires("nan-comparison", &["g(a == .nan)", "g(a != Double.nan)"]);
    silent("nan-comparison", &["g(a.isNaN)"]);
}

#[test]
fn branches_that_say_too_much_are_reported() {
    fires("empty-block", &["if a {\n}"]);
    silent(
        "empty-block",
        &["if a {\n// not yet\n}", "if a {\n} else {\ng()\n}"],
    );
    fires(
        "collapsible-if",
        &[
            "if a {\nif let b {\ng(b)\n}\n}",
            "if a {\ng()\n} else {\nif b {\nh()\n}\n}",
        ],
    );
    silent(
        "collapsible-if",
        &[
            "if a {\nif b {\ng()\n} else {\nh()\n}\n}",
            "if a {\nif b {\ng()\n}\nh()\n}",
            "if a {\n// why\nif b {\ng()\n}\n}",
            "if #available(iOS 26, *) {\nif b {\ng()\n}\n}",
        ],
    );
    fires(
        "needless-bool",
        &[
            "x = a == b ? true : false",
            "if a {\nreturn true\n} else {\nreturn false\n}",
            "if a {\nreturn true\n}\nreturn false",
        ],
    );
    silent(
        "needless-bool",
        &[
            "if let a {\nreturn true\n}\nreturn false",
            "if a {\nreturn false\n}\nif b {\nreturn false\n}\nreturn true",
        ],
    );
}

#[test]
fn leftovers_and_slow_searches_are_reported() {
    fires("debug", &["debugPrint(a)", "dump(a)"]);
    silent("debug", &["debugPrint(a, to: &text)", "log.debug(a)"]);
    fires("placeholder", &["fatalError(\"Not implemented\")"]);
    silent(
        "placeholder",
        &["fatalError(\"init(coder:) has not been implemented\")"],
    );
    fires(
        "filter-next",
        &["g(a.filter { $0.b }.first)", "g(a.filter(\\.b).isEmpty)"],
    );
    silent(
        "filter-next",
        &[
            "g(a.lazy.filter { $0.b }.first)",
            "g(a.first { $0.b })",
            "g(a.filter(b).first)",
        ],
    );
    fires(
        "scattered-environment",
        &["g(ProcessInfo.processInfo.environment[\"A\"])"],
    );
    let settings = in_function("g(ProcessInfo.processInfo.environment[\"A\"])");
    assert_silent(
        "Sources/App/Configuration.swift",
        "scattered-environment",
        &[&settings],
    );
}

#[test]
fn delegates_that_are_kept_are_reported() {
    let in_type = |of: &str, line: &str| format!("{of} A {{\n  {line}\n}}\n");
    let kept = "var delegate: ADelegate?";
    let rule = "retain-cycle";
    assert_fires(FILE, rule, &[&in_type("class", kept)]);
    assert_fires(
        FILE,
        rule,
        &[&in_type("final class", "var delegate: (any ADelegate)?")],
    );
    let fine = [
        "weak var delegate: ADelegate?",
        "var delegate: ADelegate? { other.delegate }",
        "var sessionDelegate: SessionBridge?",
        "func f() { var delegate: ADelegate? }",
    ];
    for line in fine {
        assert_silent(FILE, rule, &[&in_type("class", line)]);
    }
    for of in ["struct", "extension"] {
        assert_silent(FILE, rule, &[&in_type(of, kept)]);
    }
}

#[test]
fn tests_that_cannot_fail_are_reported() {
    let checks = |name: &str, body: &str| lint(TEST, &in_test(name, body));
    assert_eq!(checks("testA", "load()\n_ = b.c"), []);
    assert_eq!(checks("testA", "a.load()"), [("missing-assertion", 4)]);
    assert_eq!(checks("testA", ""), [("empty-test", 4)]);
    assert_eq!(
        checks("testA", "XCTAssertTrue(true)"),
        [("constant-assertion", 5)]
    );
    assert_eq!(
        checks("testA", "throw XCTSkip()\na.b()"),
        [("skipped-test", 5)]
    );
    for body in [
        "XCTAssertEqual(a.b, 1)",
        "expect(a.b) == 1",
        "try a.load()",
        "self.verify()",
    ] {
        assert_eq!(checks("testA", body), []);
    }
    assert_eq!(checks("testDoesNotCrash", "a.load()"), []);
    assert_eq!(checks("helper", "a.load()"), []);
    let marked = |trait_: &str, body: &str| {
        lint(
            TEST,
            &format!("import Testing\n\n@Test{trait_} func a() {{\n  {body}\n}}\n"),
        )
    };
    assert_eq!(marked("", "a.load()"), [("missing-assertion", 3)]);
    assert_eq!(marked("", "#expect(true)"), [("constant-assertion", 4)]);
    assert_eq!(
        marked("(.disabled())", "#expect(a.b)"),
        [("skipped-test", 3)]
    );
    assert_eq!(marked("(.disabled(\"no server\"))", "#expect(a.b)"), []);
    assert_eq!(marked("", "#expect(a.b)"), []);
}

fn sorted(source: &str) -> Option<String> {
    let findings = findings(FILE, source);
    let fixed = xfmt_lint::apply(source.as_bytes(), &findings)?;
    Some(String::from_utf8(fixed).unwrap())
}

#[test]
fn imports_are_sorted_in_the_groups_of_swift_format() {
    let source = "import B\n@testable import D\nimport class A.C\n// for a\nimport A // yes\nimport B\n\nf()\n";
    let expected =
        "// for a\nimport A // yes\nimport B\n\nimport class A.C\n\n@testable import D\n\nf()\n";
    assert_eq!(sorted(source).unwrap(), expected);
    assert_eq!(sorted(expected), None);
}

#[test]
fn imports_keep_their_place_if_a_comment_could_lose_its_own() {
    let rule = "unsorted-imports";
    let about_first = "// B comes first.\nimport B\nimport A\n";
    assert_fires(FILE, rule, &[about_first]);
    assert_eq!(sorted(about_first), None);
    assert_silent(
        FILE,
        rule,
        &[
            "import B\n// A section.\n\nimport A\n",
            "import B\n// swift-format-ignore\nimport A\n",
            "import B; import A\n",
            "import A\n@testable import B\n",
        ],
    );
}

#[test]
fn large_swift_files_take_linear_time() {
    let shapes = [
        "a!".to_owned() + &".b!".repeat(20_000),
        "a.b == a.b\n".repeat(20_000),
        "import B\n".repeat(20_000) + "import A\n",
        "if a { } else ".repeat(20_000) + "{ }",
        "try? a()\n".repeat(20_000),
        "let x = a.filter { $0 }.first\n".repeat(20_000),
        "Task { try a() }\n".repeat(20_000),
        format!("switch a {{\n{}}}", "case b: c()\n".repeat(20_000)),
    ];
    for source in shapes {
        let start = Instant::now();
        findings(FILE, &source);
        let took = start.elapsed();
        let head: String = source.chars().take(20).collect();
        assert!(took < Duration::from_secs(5), "{head} took {took:?}");
    }
}
