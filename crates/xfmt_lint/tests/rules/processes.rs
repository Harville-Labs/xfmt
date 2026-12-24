use crate::support::{assert_fires, assert_silent};

const RULE: &str = "unchecked-process";

#[test]
fn the_exit_status_of_a_command_in_rust_is_read() {
    let broken = [
        "fn f() -> R {\n    Command::new(\"git\").arg(\"pull\").status()?;\n}\n",
        "async fn f() -> R {\n    std::process::Command::new(\"git\").status().await.context(\"git\")?;\n}\n",
        "fn f() {\n    let mut git = Command::new(\"git\");\n    git.arg(\"pull\");\n    git.status().unwrap();\n}\n",
        "fn f(git: &mut Command) -> R {\n    git.output()?;\n}\n",
        "fn f() -> R {\n    let log = Command::new(\"git\").arg(\"log\").output()?;\n    Ok(String::from_utf8(log.stdout)?)\n}\n",
    ];
    assert_fires("a.rs", RULE, &broken);
    assert_silent("tests/a.rs", RULE, &broken);
    assert_silent(
        "a.rs",
        RULE,
        &[
            "fn f() -> R {\n    let status = Command::new(\"git\").status()?;\n}\n",
            "fn f() -> R {\n    let _ = Command::new(\"git\").status();\n}\n",
            "fn f() -> R {\n    if !Command::new(\"git\").status()?.success() { bail!(\"git\"); }\n}\n",
            "fn f() -> R {\n    surface.status()?;\n}\n",
            "fn f() -> R {\n    let log = Command::new(\"git\").output()?;\n    ensure!(log.status.success());\n    Ok(String::from_utf8(log.stdout)?)\n}\n",
            "fn f() -> R {\n    let log = Command::new(\"git\").output()?;\n    check(&log)?;\n    Ok(String::from_utf8(log.stdout)?)\n}\n",
            "fn f() -> R {\n    let log = Command::new(\"git\").output()?;\n    println!(\"{log:?}\");\n    Ok(String::from_utf8(log.stdout)?)\n}\n",
        ],
    );
}

#[test]
fn the_error_of_a_command_in_go_is_read() {
    let wrap = |body: &str| {
        format!(
            "package a\n\nimport \"os/exec\"\n\nfunc f() error {{\n\tcmd := exec.Command(\"git\", \"pull\")\n{body}\n}}\n"
        )
    };
    let broken = [
        "\tcmd.Run()\n\treturn nil",
        "\texec.Command(\"git\").Run()\n\treturn nil",
    ]
    .map(wrap);
    assert_fires("a.go", RULE, &broken.each_ref().map(String::as_str));
    let fine = [
        "\treturn cmd.Run()",
        "\t_ = cmd.Run()\n\treturn nil",
        "\tgo cmd.Wait()\n\treturn nil",
        "\tcmd.Process.Kill()\n\tcmd.Wait()\n\treturn nil",
        "\tserver.Run()\n\treturn nil",
    ]
    .map(wrap);
    assert_silent("a.go", RULE, &fine.each_ref().map(String::as_str));
}

#[test]
fn the_exit_status_of_a_process_in_swift_is_read() {
    let wrap = |rest: &str| {
        format!(
            "func f() throws {{\n    let process = Process()\n    try process.run()\n    process.waitUntilExit()\n{rest}}}\n"
        )
    };
    assert_fires("a.swift", RULE, &[&wrap("")]);
    assert_silent(
        "a.swift",
        RULE,
        &[
            &wrap("    guard process.terminationStatus == 0 else { throw Failed() }\n"),
            "func f(process: Runner) {\n    process.waitUntilExit()\n}\n",
        ],
    );
}

#[test]
fn an_assert_in_c_does_nothing_that_the_program_needs() {
    let rule = "unsafe-assert";
    for path in ["a.c", "a.cpp"] {
        assert_fires(
            path,
            rule,
            &[
                "void f(int n) {\n    assert(n++ < 4);\n}\n",
                "void f(FILE *file) {\n    assert(fclose(file) == 0);\n}\n",
                "void f(void) {\n    assert((p = malloc(4)) != NULL);\n}\n",
                "void f(int n) {\n    assert((n -= 2) > 0);\n}\n",
            ],
        );
        assert_silent(
            path,
            rule,
            &[
                "void f(int n) {\n    assert(n + 1 <= 4 && a == b && c != d);\n}\n",
                "void f(int n) {\n    assert(n - -1 >= 4 && \"n = 4\");\n    static_assert(sizeof(n) == 4);\n}\n",
                "#undef NDEBUG\n#include <assert.h>\nvoid f(int n) {\n    assert(n++ < 4);\n}\n",
            ],
        );
    }
    assert_fires(
        "a.cpp",
        rule,
        &["void f() {\n    assert(seen.insert(name).second);\n}\n"],
    );
    assert_silent(
        "a_test.c",
        rule,
        &["void f(int n) {\n    assert(n++ < 4);\n}\n"],
    );
}
