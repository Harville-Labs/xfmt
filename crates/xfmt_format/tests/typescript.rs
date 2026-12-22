#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.ts", source, expected);
}

#[track_caller]
fn stays(file: &str, source: &str) {
    file_formats(file, source, source);
}

#[test]
fn small_statements_take_one_form() {
    let cases = [
        (
            "const a='b',c = [1,2,]",
            "const a = \"b\",\n  c = [1, 2];\n",
        ),
        ("if(a)b();else c()", "if (a) b();\nelse c();\n"),
        ("x = a=>a+1", "x = (a) => a + 1;\n"),
        ("let a : string|undefined", "let a: string | undefined;\n"),
        ("type A={b:C;d?:E}", "type A = { b: C; d?: E };\n"),
        ("x = 'say \"hi\"'", "x = 'say \"hi\"';\n"),
        ("x = {'a':1,'b':2}", "x = { a: 1, b: 2 };\n"),
        ("x = 0XAB + .5 + 5.", "x = 0xab + 0.5 + 5;\n"),
        (
            "import {a,b as c} from 'd'",
            "import { a, b as c } from \"d\";\n",
        ),
        ("for(;;){}", "for (;;) {}\n"),
    ];
    for (source, expected) in cases {
        formats(source, expected);
    }
}

#[test]
fn automatic_semicolons_end_the_same_statements() {
    let cases = [
        ("a\nb", "a;\nb;\n"),
        ("a\n++b", "a;\n++b;\n"),
        ("a\n(b)", "a(b);\n"),
        ("a\n/b/g", "a / b / g;\n"),
        (
            "function f() { return\na }",
            "function f() {\n  return;\n  a;\n}\n",
        ),
        ("for (;;) { break\na }", "for (;;) {\n  break;\n  a;\n}\n"),
        ("let x = a\n;[b].c()", "let x = a;\n[b].c();\n"),
        ("type\nA = 1", "type;\nA = 1;\n"),
    ];
    for (source, expected) in cases {
        formats(source, expected);
    }
}

#[test]
fn a_slash_or_an_angle_bracket_is_read_by_its_place() {
    let cases = [
        ("x = a/b/c", "x = a / b / c;\n"),
        ("x = (a)/b/c", "x = a / b / c;\n"),
        ("if (a) /b/.test(c)", "if (a) /b/.test(c);\n"),
        ("x = /[/]'/g", "x = /[/]'/g;\n"),
        ("f(a<b, c>d)", "f(a < b, c > d);\n"),
        ("f(a<b, c>(d))", "f(a<b, c>(d));\n"),
        ("x = a<b>>c", "x = a < b >> c;\n"),
        ("let x:A<B<C>>=y", "let x: A<B<C>> = y;\n"),
        ("x = <T>(a:T)=>a", "x = <T>(a: T) => a;\n"),
        ("x = <T>a", "x = <T>a;\n"),
        ("x = (a, b)", "x = (a, b);\n"),
        ("x = a ? (b) : c => d", "x = a ? b : (c) => d;\n"),
    ];
    for (source, expected) in cases {
        formats(source, expected);
    }
}

#[test]
fn parentheses_that_matter_stay() {
    for source in [
        "(a ?? b) || c;\n",
        "(-a) ** b;\n",
        "(a, b).c;\n",
        "(function () {})();\n",
        "({}).a;\n",
        "(await a).b;\n",
        "new (a())();\n",
        "(a?.b).c;\n",
        "let x = (yield_, b);\n",
        "type A = (B | C)[];\n",
        "type A = B & (C & D);\n",
        "type A = B & (C extends D ? E : F);\n",
    ] {
        stays("a.ts", source);
    }
}

#[test]
fn template_text_never_changes() {
    for source in [
        "x = `a  ${b}  \n   c\t`;\n",
        "x = `${`a  ${b}`}  //  no comment`;\n",
        "x = tag`\\u{  ${a}`;\n",
    ] {
        stays("a.js", source);
    }
    formats("x = `a\r\n  b`", "x = `a\n  b`;\n");
    formats("x = `a  ${ b+c }  d`", "x = `a  ${b + c}  d`;\n");
}

#[test]
fn jsx_text_keeps_the_spaces_that_show() {
    let cases = [
        ("x = <p>http://a  b</p>", "x = <p>http://a b</p>;\n"),
        ("x = <p>it's {a} </p>", "x = <p>it's {a} </p>;\n"),
        ("x = <p>\n  a\n  {b}\n</p>", "x = <p>a{b}</p>;\n"),
        (
            "x = <p>\n  a\n  <b/></p>",
            "x = (\n  <p>\n    a\n    <b />\n  </p>\n);\n",
        ),
        ("x = <A b='c' d={'e'}/>", "x = <A b=\"c\" d={\"e\"} />;\n"),
        ("x = <><b/></>", "x = (\n  <>\n    <b />\n  </>\n);\n"),
    ];
    for (source, expected) in cases {
        file_formats("a.tsx", source, expected);
    }
}

#[test]
fn a_sole_bracketed_item_shares_the_brackets_around_it() {
    let long =
        "origin: \"https://example.com\", credentials: true, methods: [\"GET\", \"POST\", \"PUT\"]";
    let lines = "  origin: \"https://example.com\",\n  credentials: true,\n  \
                 methods: [\"GET\", \"POST\", \"PUT\"],\n  age: 600,\n";
    for (open, close) in [
        ("app.use(cors({", "}));\n"),
        ("use([{", "}]);\n"),
        ("use(await load({", "}));\n"),
        ("use(new Cors({", "}));\n"),
        ("use(one(two({", "})));\n"),
    ] {
        formats(
            &format!("{open} {long}, age: 600 {close}"),
            &format!("{open}\n{lines}{close}"),
        );
    }
}

#[test]
fn comments_keep_their_order_and_place() {
    stays(
        "a.ts",
        "// one\nf(/* two */ a, // three\n  b);\n// four\n"
            .replace(
                "f(/* two */ a, // three\n  b);",
                "f(\n  /* two */ a, // three\n  b,\n);",
            )
            .as_str(),
    );
    formats(
        "if (a) { // one\n  b\n  // two\n} // three\nelse { c }",
        "if (a) {\n  // one\n  b;\n  // two\n} // three\nelse {\n  c;\n}\n",
    );
}

#[test]
fn switched_off_code_is_kept_byte_for_byte() {
    for marker in ["// biome-ignore format: a table", "// prettier-ignore"] {
        formats(
            &format!("{marker}\nconst a  = [1,0,\n   0,1]\nlet  b"),
            &format!("{marker}\nconst a  = [1,0,\n   0,1]\nlet b;\n"),
        );
    }
}

#[test]
fn the_start_of_a_file_is_kept() {
    formats(
        "#!/usr/bin/env node\nlet  a",
        "#!/usr/bin/env node\nlet a;\n",
    );
    formats("\u{feff}let  a\r\nlet b", "\u{feff}let a;\nlet b;\n");
    formats("\"use strict\"\na", "\"use strict\";\na;\n");
    formats("", "");
}

#[test]
fn names_with_escapes_are_read() {
    stays("a.js", "var \\u0061b = 2;\nvar b\\u{61} = 2;\n");
}

#[test]
fn code_that_is_not_understood_is_refused() {
    for source in [
        "x = (1",
        "x = 1)",
        "x = [1}",
        "x = 'a",
        "x = `a",
        "x = `${a`",
        "x = /a",
        "/* a",
        "a b",
        "if (a",
        "class {",
        "x = \\q",
        "var a\\u{61 = 1",
        "x\u{2028}++\ny",
        "x \u{2029}y",
        "(let)[a] = 1",
    ] {
        let result = format_file("a.ts", source);
        assert!(result.is_err(), "{source:?} gave {result:?}");
    }
}

#[test]
fn hostile_input_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "(",
        "[",
        "{",
        ")",
        "}",
        "<",
        ">",
        "f(",
        "x[",
        "a<",
        "a<b>(",
        "`${",
        "`",
        "'",
        "\"",
        "'\\",
        "\\",
        "\\u",
        "\\u{",
        "/",
        "//",
        "/*",
        "// a\n",
        "/**/",
        "\n",
        ";",
        "a;",
        "!",
        "-",
        "a+",
        "a?b:",
        "a?",
        "a=>",
        "(a)=>",
        "(a=",
        "async(",
        "async ",
        "a.b",
        "a.b()",
        "a?.",
        "@a ",
        "a,",
        "'a'",
        "if(a)",
        "else ",
        "if(a){",
        "...",
        "a=",
        "a**",
        "a??",
        "new ",
        "class{",
        "class a{b=",
        "type a=",
        "type a=b|",
        "type a=(",
        "let a:",
        "let a:(",
        "let a:{b:",
        "a as ",
        "typeof ",
        "await ",
        "yield ",
        "function(){",
        "import(",
        "switch(a){case b:",
        "<a>",
        "<a b={",
        "<a>{",
        "</a>",
        "<T,>(",
        "0",
        "0x",
        "1e",
        ".",
        "#",
        "\u{feff}",
        "\t",
        "// prettier-ignore\n",
        "a:",
        "do ",
        "for(",
        "(\n",
        "(//\n",
        "[//\n,",
        "x={a:",
    ];
    let start = Instant::now();
    for file in ["a.ts", "a.tsx"] {
        for fragment in fragments {
            for source in [
                fragment.repeat(20_000),
                format!("x = ({}", fragment.repeat(20_000)),
                format!("x = ({})", fragment.repeat(20_000)),
            ] {
                let began = Instant::now();
                if let Ok(formatted) = format_file(file, &source) {
                    let again = format_file(file, &formatted).unwrap();
                    assert!(again == formatted, "{fragment:?} is unstable in {file}");
                }
                let seconds = began.elapsed().as_secs();
                assert!(seconds < 10, "{fragment:?} took {seconds} s in {file}");
            }
        }
    }
    assert!(start.elapsed().as_secs() < 60, "took {:?}", start.elapsed());
}
