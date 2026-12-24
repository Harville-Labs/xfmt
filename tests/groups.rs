#![allow(clippy::unwrap_used)]

mod support;

use std::{fs, path::Path, process::Command};

use support::folder;
use tempfile::TempDir;

const SETTINGS: &str = "[[check]]\nname = \"types\"\nrun = \"cat out.txt; false\"\n";
const HINT: &str = "(`xfmt --only types --no-groups` lists all)";

const ROWS: &str = "def area(width: str, height: int) -> int:\n    return int(width) * height\n\n\n\
                    def read_row(path: str) -> Row | None:\n    return None\n";
const CALLS: &str = "a = area(1, 2)\nb = area(two, 2)\nc = area(x.size, 2)\nd = area(4, 2)\n\
                     e = area(5, 2)\nf = read_row(\"a\")\n";

/// Makes a project whose type checker prints this.
fn project(output: &str, files: &[(&str, &str)]) -> TempDir {
    let start = [
        (".git/HEAD", ""),
        ("xfmt.toml", SETTINGS),
        ("out.txt", output),
    ];
    folder(&[&start, files].concat())
}

/// Returns what the check finds.
fn found(folder: &Path, arguments: &[&str]) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(["--only", "types"])
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    let findings = String::from_utf8(output.stdout).unwrap();
    let code = i32::from(!findings.is_empty());
    assert_eq!(output.status.code(), Some(code), "{findings}");
    findings.lines().map(str::to_owned).collect()
}

/// What mypy prints for the first calls of `area` in `calls.py`.
fn mypy(calls: usize) -> String {
    let error = |line| {
        format!(
            "calls.py:{line}: error: Argument 1 to \"area\" has incompatible type \"int\"; \
             expected \"str\"  [arg-type]\n"
        )
    };
    (1..=calls).map(error).collect()
}

#[test]
fn errors_with_one_parameter_are_one_finding_at_its_declaration() {
    let folder = project(&mypy(5), &[("rows.py", ROWS), ("calls.py", CALLS)]);
    let expected = format!(
        "./rows.py:1:5 types: 5 errors with `area`, which is declared here, at ./calls.py:1:1, \
         ./calls.py:2:1, ./calls.py:3:1 and 2 more {HINT}: error: Argument 1 to \"area\" has \
         incompatible type \"int\"; expected \"str\"  [arg-type]"
    );
    assert_eq!(found(folder.path(), &[]), [expected]);
    assert_eq!(found(folder.path(), &["--no-groups"]).len(), 5);

    let folder = project(&mypy(2), &[("rows.py", ROWS), ("calls.py", CALLS)]);
    assert_eq!(found(folder.path(), &[]).len(), 2);
}

#[test]
fn ty_and_rustc_say_where_the_declaration_is() {
    let ty = |line, code: &str, found| {
        format!(
            "error[invalid-argument-type]: Argument to function `area` is incorrect\n --> \
             calls.py:{line}:10\n  |\n{line} | {code}\n  |          ^ Expected `str`, found \
             `{found}`\ninfo: Function defined here\n --> rows.py:1:5\n  |\n1 | def area(width: str, \
             height: int) -> int:\n  |     ^^^^ ---------- Parameter declared here\n\n"
        )
    };
    let output = [
        ty(1, "a = area(1, 2)", "Literal[1]"),
        ty(2, "b = area(two, 2)", "int"),
        ty(3, "c = area(x.size, 2)", "int"),
    ]
    .concat();
    let folder = project(&output, &[("rows.py", ROWS), ("calls.py", CALLS)]);
    let findings = found(folder.path(), &[]);
    assert_eq!(findings.len(), 1, "{findings:?}");
    let start = "./rows.py:1:10 types: 3 errors with `width` of `area`, which is declared here, at \
                 ./calls.py:1:10, ./calls.py:2:10, ./calls.py:3:10 (";
    assert!(findings[0].starts_with(start), "{findings:?}");
    assert!(findings[0].ends_with("is incorrect: Expected `str`, found `Literal[1]`"));

    let rustc = |line| {
        format!(
            "error[E0308]: mismatched types\n --> main.rs:{line}:10\n  |\n{line} |     area({line}{line});\n  \
             |     ---- ^^ expected `&str`, found integer\n  |\nnote: function defined here\n --> \
             lib.rs:1:8\n  |\n1 | pub fn area(width: &str) {{}}\n  |        ^^^^\n\n"
        )
    };
    let output: String = (1..=3).map(rustc).collect();
    let main = "    area(11);\n    area(22);\n    area(33);\n";
    let folder = project(
        &output,
        &[
            ("lib.rs", "pub fn area(width: &str) {}\n"),
            ("main.rs", main),
        ],
    );
    let findings = found(folder.path(), &[]);
    let start = "./lib.rs:1:8 types: 3 errors with `area`, which is declared here, at ";
    assert!(
        findings.len() == 1 && findings[0].starts_with(start),
        "{findings:?}"
    );
}

#[test]
fn errors_with_one_returned_value_stay_at_the_first_and_name_the_function() {
    let lib = "export const readRow = (path: string): Row | null => null\n\nexport interface Row {\n  \
               name: string\n}\n";
    let main = "const row = readRow('a')\nlog(row.name)\nlog(row.size)\nlog(readRow('b').name)\n";
    let output = "main.ts(2,5): error TS18047: 'row' is possibly 'null'.\n\
                  main.ts(3,5): error TS18047: 'row' is possibly 'null'.\n\
                  main.ts(4,5): error TS2531: Object is possibly 'null'.\n";
    let folder = project(output, &[("lib.ts", lib), ("main.ts", main)]);
    let expected = format!(
        "./main.ts:2:5 types: 3 errors with what `readRow` returns, declared at ./lib.ts:1:14. \
         Also at ./main.ts:3:5, ./main.ts:4:5 {HINT}: error TS18047: 'row' is possibly 'null'."
    );
    assert_eq!(found(folder.path(), &[]), [expected]);
}

#[test]
fn a_missing_member_and_a_missing_module_are_one_finding_each() {
    let error = |line, text| format!("a.ts({line},1): error {text}\n");
    let output: String = (1..=3)
        .flat_map(|line| {
            [
                error(
                    line,
                    "TS2339: Property 'nme' does not exist on type 'Row<any>'.",
                ),
                error(
                    line,
                    "TS2339: Property 'value' does not exist on type 'EventTarget'.",
                ),
                error(line, "TS2307: Cannot find module 'yaml' or its types."),
                error(line, "TS2307: Cannot find module './yaml' or its types."),
                error(
                    line,
                    "TS2322: Type 'string' is not assignable to type 'number'.",
                ),
            ]
        })
        .collect();
    let folder = project(&output, &[("a.ts", "interface Row<T> {}\n\n\n")]);
    let findings = found(folder.path(), &[]);
    let groups: Vec<_> = findings
        .iter()
        .filter(|finding| finding.contains(" errors with "))
        .collect();
    assert_eq!((findings.len(), groups.len()), (11, 2), "{findings:?}");
    assert!(groups[0].contains("`nme` of `Row`, declared at ./a.ts:1:11. Also at "));
    assert!(groups[1].contains("3 errors with `yaml`. Also at "));
}

#[test]
fn errors_without_proof_of_one_cause_stay_as_they_are() {
    let calls = CALLS.replace("two", "x.size").replace("(1,", "(x.size,");
    let optional = mypy(5).replace("type \"int\"", "type \"str | None\"");
    let partly = optional.replace("expected \"str\"", "expected \"str | int\"");
    let either = ROWS.replace("width: str", "width: str | int");
    let twice = [ROWS, ROWS].concat();
    let other = ROWS.replace("width: str", "width: bytes");
    for (output, rows, calls) in [
        (mypy(3), ROWS, &*calls),
        (optional, ROWS, CALLS),
        (partly, &*either, CALLS),
        (mypy(5), &*twice, CALLS),
        (mypy(5), &*other, CALLS),
        (mypy(5), "", CALLS),
    ] {
        let folder = project(&output, &[("rows.py", rows), ("calls.py", calls)]);
        let findings = found(folder.path(), &[]);
        assert_eq!(findings, found(folder.path(), &["--no-groups"]));
        assert_eq!(findings.len(), output.lines().count());
    }
}

#[test]
fn a_parameter_is_not_blamed_for_what_one_function_returns() {
    let lib = "export const show = (name: string) => name\nexport const find = (key: string): Path => \
               key\n";
    let main = "show(find('a'))\nconst path = find('b')\nshow(path)\nshow(find('c'))\n";
    let error = |line| {
        format!(
            "main.ts({line},6): error TS2345: Argument of type 'Path' is not assignable to \
             parameter of type 'string'.\n"
        )
    };
    let output: String = [1, 3, 4].map(error).concat();
    let folder = project(&output, &[("lib.ts", lib), ("main.ts", main)]);
    let findings = found(folder.path(), &[]);
    let start =
        "./main.ts:1:6 types: 3 errors with what `find` returns, declared at ./lib.ts:2:14.";
    assert!(
        findings.len() == 1 && findings[0].starts_with(start),
        "{findings:?}"
    );
}

#[test]
fn a_function_with_a_new_parameter_is_found_only_where_it_is_imported() {
    let error =
        |line| format!("calls.py:{line}: error: Too many arguments for \"area\"  [call-arg]\n");
    let output: String = (1..=3).map(error).collect();
    for (import, count) in [
        ("from rows import area\n", 1),
        ("from shapes import area\n", 3),
    ] {
        let calls = [import, CALLS].concat();
        let folder = project(&output, &[("rows.py", ROWS), ("calls.py", &calls)]);
        assert_eq!(found(folder.path(), &[]).len(), count, "{import}");
    }
}

#[test]
fn a_function_that_has_the_parameter_is_not_blamed_for_an_unexpected_one() {
    let start = "calls.py:1: error: Unexpected keyword argument";
    for (name, count) in [("height", 3), ("depth", 1)] {
        let output: String = (1..=3)
            .map(|line| {
                let start = start.replace(":1:", &format!(":{line}:"));
                format!("{start} \"{name}\" for \"area\"  [call-arg]\n")
            })
            .collect();
        let calls = ["from rows import area\n", CALLS].concat();
        let folder = project(&output, &[("rows.py", ROWS), ("calls.py", &calls)]);
        assert_eq!(found(folder.path(), &[]).len(), count, "{name}");
    }
}

#[test]
fn an_allowed_place_or_one_outside_the_run_does_not_count() {
    let more = mypy(4).replace("calls.py", "old.py");
    let output = [mypy(5), more].concat();
    let files = [("rows.py", ROWS), ("calls.py", CALLS), ("old.py", CALLS)];
    let folder = project(&output, &files);
    let settings = [SETTINGS, "paths = [\"*.py\"]\n"].concat();
    let path = folder.path().join("xfmt.toml");
    fs::write(&path, &settings).unwrap();
    assert!(found(folder.path(), &[])[0].contains(" 9 errors with "));
    let findings = found(folder.path(), &["calls.py"]);
    assert_eq!(findings.len(), 1);
    let start = "calls.py:1:1 types: 5 errors with `area`, declared at rows.py:1:5. Also at ";
    assert!(findings[0].starts_with(start), "{findings:?}");

    let allow =
        "\n[[allow]]\nrule = \"types\"\npaths = [\"/old.py\"]\nreason = \"It goes away.\"\n";
    fs::write(&path, [&*settings, allow].concat()).unwrap();
    assert!(found(folder.path(), &[])[0].contains(" 5 errors with "));
}

#[test]
fn what_a_script_prints_is_never_grouped() {
    let output =
        "calls.py:1:1: Use `area`.\ncalls.py:2:1: Use `area`.\ncalls.py:3:1: Use `area`.\n";
    let folder = project(output, &[("rows.py", ROWS), ("calls.py", CALLS)]);
    assert_eq!(found(folder.path(), &[]).len(), 3);
}
