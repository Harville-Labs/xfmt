#![allow(clippy::unwrap_used)]

use std::path::Path;

use xfmt_syntax::{Kind, Scanner, for_path};

fn comments(file: &str, source: &str) -> Vec<String> {
    let scanner = Scanner::new(for_path(Path::new(file)).unwrap().1);
    let mut found = Vec::new();
    let mut previous_end = 0;
    scanner.scan(source.as_bytes(), |span| {
        assert!(
            previous_end <= span.start && span.start < span.end,
            "{file}: {span:?}"
        );
        assert!(span.end <= source.len(), "{file}: {span:?}");
        previous_end = span.end;
        if span.kind != Kind::String {
            found.push(source[span.start..span.end].to_owned());
        }
    });
    found
}

#[test]
fn python_ignores_hashes_in_strings_and_nested_f_strings() {
    let source = r##"
a = "# no"  # one
b = f"{d["#a"]}"  # two
c = f'{'"'}'  # three
d = rf"\{x!r:#x}"  # four
e = f"""{
    x  # five
}"""
f = f"{{# no}}"  # six
"##;
    let expected = ["# one", "# two", "# three", "# four", "# five", "# six"];
    assert_eq!(comments("a.py", source), expected);
}

#[test]
fn a_backslash_does_not_escape_a_brace_in_an_f_string() {
    let source = "a = rf'\\{{[{x}]'  # one\nb = f'\\N{NUMBER SIGN}{\"#\"}'  # two\n";
    assert_eq!(comments("a.py", source), ["# one", "# two"]);
    let source = "c = rf'\\{d['#']}'  # three\n";
    assert_eq!(comments("a.py", source), ["# three"]);
}

#[test]
fn rust_tells_lifetimes_chars_and_raw_strings_apart() {
    let source = r###"
fn f<'a>(x: &'a str) {} // one
let q = '"'; // two
let e = '\''; // three
let r = r#"// no " "#; /* four /* nested */ */
let u = 'é'; // five
"###;
    let expected = [
        "// one",
        "// two",
        "// three",
        "/* four /* nested */ */",
        "// five",
    ];
    assert_eq!(comments("a.rs", source), expected);
}

#[test]
fn cpp_handles_raw_strings_and_digit_separators() {
    let source = "int n = 1'000'000; // one\nauto s = R\"x(// no )\" )x\"; // two\nchar c = '\"'; // three\n";
    assert_eq!(comments("a.cpp", source), ["// one", "// two", "// three"]);
}

#[test]
fn typescript_handles_regexes_and_nested_templates() {
    let source = "const r = /[/\"]\\//g; // one\nconst t = `// no ${f(`${a /* two */}`)}`; // three\nconst d = a / b / c; // four\n";
    assert_eq!(
        comments("a.ts", source),
        ["// one", "/* two */", "// three", "// four"]
    );
}

#[test]
fn shell_and_yaml_need_a_word_boundary_before_a_comment() {
    assert_eq!(comments("a.sh", "echo ${x#y} $# a#b # one\n"), ["# one"]);
    assert_eq!(comments("a.yaml", "url: http://x/#y # one\n"), ["# one"]);
}

#[test]
fn an_apostrophe_in_jsx_text_does_not_hide_a_later_comment() {
    assert_eq!(comments("a.tsx", "<p>Don't</p> // one\n"), ["// one"]);
}

#[test]
fn luau_has_long_brackets_and_values_in_backtick_strings() {
    let source = "#!/usr/bin/env lune\nlocal a = [==[ -- no ]] ]==] -- one\n--[=[ two\n]] ]=]\n\
        local b = `-- no {f({ x = 1 } --[[ three ]])} \\{ -- no` -- four\n\
        local c = '\\z\n  -- no' -- five\nt[a[1]] = 2 -- six\n";
    let expected = [
        "#!/usr/bin/env lune",
        "-- one",
        "--[=[ two\n]] ]=]",
        "--[[ three ]]",
        "-- four",
        "-- five",
        "-- six",
    ];
    assert_eq!(comments("a.luau", source), expected);
    assert_eq!(comments("a.lua", source), expected);
}

#[test]
fn hostile_input_scans_in_linear_time() {
    let fragments = [
        "f\"{", "`${", "'", "\"", "'\\", "'\\\"\\", "/*", "r#\"", "R\"(", "R\"", "/[", "=/", "1'",
        "#", "\\", "{", "f\"{x:{", "`{", "--[[\n", "[=[", "\"\\",
    ];
    for file in [
        "a.py", "a.rs", "a.cpp", "a.ts", "a.sh", "a.sql", "a.luau", "a.html",
    ] {
        for fragment in fragments {
            comments(file, fragment);
            comments(file, &fragment.repeat(100_000));
        }
    }
}

#[test]
fn jsx_text_is_not_code() {
    let source = r#"
const a = <p title='it"s'>http://x don't {/* one */} <b /> // no {x /* two */}</p>; // three
const b = cond && <A<() => void> /* four */ x={"//"} {...y}><>/* no */</></A>; // five
const c = a < b; // six
"#;
    let expected = [
        "/* one */",
        "/* two */",
        "// three",
        "/* four */",
        "// five",
        "// six",
    ];
    assert_eq!(comments("a.tsx", source), expected);
    assert_eq!(comments("a.js", source), expected);
}

#[test]
fn type_parameters_and_casts_are_not_jsx() {
    let source = "const f = <T,>(x: T) => x; // one\nconst g = <T extends U>(x: T) => x; // two\n";
    assert_eq!(comments("a.tsx", source), ["// one", "// two"]);
    let source = "const h = <T>x; // three\n";
    assert_eq!(comments("a.ts", source), ["// three"]);
}
