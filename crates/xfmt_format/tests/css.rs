#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.css", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[track_caller]
fn declares(source: &str, expected: &str) {
    formats(
        &format!("a{{{source}}}"),
        &format!("a {{\n{expected}\n}}\n"),
    );
}

#[track_caller]
fn is_refused(source: &str, reason: &str) {
    let error = format_file("a.css", source).unwrap_err();
    assert!(error.reason.contains(reason), "{error}");
}

#[test]
fn every_declaration_and_selector_has_its_own_line() {
    formats(
        "a,b>c , d   e{color:red;;margin:0 1px}\n\n\n\nf{}",
        "a,\nb > c,\nd e {\n  color: red;\n  margin: 0 1px;\n}\n\nf {\n}\n",
    );
    formats("\u{feff}a{b:c}", "\u{feff}a {\n  b: c;\n}\n");
    formats("a {\r\n  b: c\r\n}\r\n", "a {\n  b: c;\n}\n");
    stays("");
}

#[test]
fn values_have_one_spelling() {
    declares(
        "COLOR:#FFF;margin:-0.50px +.5em 1.0E+3PX 0.0;width:1e-07px",
        "  color: #fff;\n  margin: -0.5px +0.5em 1e3px 0;\n  width: 1e-7px;",
    );
    declares(
        "content:'a';quotes:'a\"b' 'it\\'s';color:INHERIT!IMPORTANT;background:url( a.png )",
        concat!(
            "  content: \"a\";\n  quotes: 'a\"b' 'it\\'s';\n",
            "  color: inherit !important;\n  background: url(a.png);",
        ),
    );
    declares(
        "transition:ease-.3s;filter:progid:X.Y(a='#FFF',b=1)",
        "  transition: ease-.3s;\n  filter: progid:X.Y(a='#FFF',b=1);",
    );
}

#[test]
fn a_space_that_means_something_stays() {
    declares(
        "width:calc(1px+2px);width:calc((1px + 2px)*3 - 4%/2)",
        "  width: calc(1px+2px);\n  width: calc((1px + 2px) * 3 - 4% / 2);",
    );
    formats("a .b.c :hover{}", "a .b.c :hover {\n}\n");
    formats("a:not( .b ) .c{}", "a:not(.b) .c {\n}\n");
    formats("a * .b{}", "a * .b {\n}\n");
    stays("@media screen and(color) {\n}\n");
    declares("a:b/**/c;d:e/**/;", "  a: b/**/c;\n  d: e /**/;");
}

#[test]
fn custom_properties_hold_anything() {
    declares("--a\\.b:c;*zoom:1", "  --a\\.b: c;\n  *zoom: 1;");
    formats(
        ":root{--a:  x   y,z;--Empty:;--space: ;--b:{c:d;e:f};--json: [1,2]}",
        concat!(
            ":root {\n  --a: x y, z;\n  --Empty:;\n  --space: ;\n",
            "  --b: {c:d;e:f};\n  --json: [1, 2];\n}\n",
        ),
    );
}

#[test]
fn a_list_with_several_words_in_a_part_takes_one_line_for_each() {
    declares(
        "transition:opacity .3s ease,color 1s;will-change:opacity,color",
        concat!(
            "  transition:\n    opacity 0.3s ease,\n    color 1s;\n",
            "  will-change: opacity, color;",
        ),
    );
    declares(
        "--shadow:0 1px red,0 2px blue",
        "  --shadow: 0 1px red, 0 2px blue;",
    );
}

#[test]
fn a_long_value_breaks_between_words_and_in_brackets() {
    let part = "x".repeat(40);
    declares(
        &format!("will-change:{part},{part},{part}"),
        &format!("  will-change:\n    {part}, {part},\n    {part};"),
    );
    declares(
        &format!("a:f({part},{part} b,{part})"),
        &format!("  a: f(\n    {part},\n    {part} b,\n    {part}\n  );"),
    );
    declares(
        &format!("a:{part} {part} {part}"),
        &format!("  a: {part} {part}\n    {part};"),
    );
}

#[test]
fn no_line_that_can_break_is_longer_than_100_columns() {
    let word = "x".repeat(92);
    declares(&format!("a:{word}x b"), &format!("  a: {word}x\n    b;"));
    declares(&format!("a:{word} b"), &format!("  a: {word} b;"));
}

#[test]
fn the_lines_of_a_grid_stay() {
    declares(
        "grid-template-areas:\"a b\"\n\n   \"c d\";grid-area:1/2/3/4;font:12px/1.5 b",
        concat!(
            "  grid-template-areas:\n    \"a b\"\n    \"c d\";\n",
            "  grid-area: 1 / 2 / 3 / 4;\n  font: 12px/1.5 b;",
        ),
    );
}

#[test]
fn long_selectors_break_before_a_combinator() {
    let name = "x".repeat(40);
    formats(
        &format!(".{name} .{name}>.{name}{{}}"),
        &format!(".{name}\n  .{name}\n  > .{name} {{\n}}\n"),
    );
}

#[test]
fn selectors_have_one_spelling() {
    formats(
        "LI:HOVER::Before,[data-X='a' i],[type=text],[tab=1],.a:NTH-child(2N+1),::part(Foo),.sm\\:B{}",
        concat!(
            "LI:hover::before,\n[data-X=\"a\" i],\n[type=\"text\"],\n[tab=1],\n",
            ".a:nth-child(2n + 1),\n::part(Foo),\n.sm\\:B {\n}\n",
        ),
    );
}

#[test]
fn nested_rules_are_indented() {
    formats(
        "a{&:hover{b:c}> .d{e:f}@media print{g:h}}",
        concat!(
            "a {\n  &:hover {\n    b: c;\n  }\n  > .d {\n    e: f;\n  }\n",
            "  @media print {\n    g: h;\n  }\n}\n",
        ),
    );
}

#[test]
fn at_rules_have_one_spelling() {
    formats(
        concat!(
            "@charset 'x';@import 'a.css'  layer(b) supports(display:grid);@layer a,b;\n",
            "@media(min-width:1px)and (400px<=width<700px),print{}\n",
            "@supports selector(a:hover) and (display:grid){}@container b (width>1px){}",
        ),
        concat!(
            "@charset 'x';\n@import \"a.css\" layer(b) supports(display: grid);\n@layer a, b;\n",
            "@media (min-width: 1px) and (400px <= width < 700px), print {\n}\n",
            "@supports selector(a:hover) and (display: grid) {\n}\n",
            "@container b (width > 1px) {\n}\n",
        ),
    );
}

#[test]
fn tailwind_directives_keep_their_words() {
    formats(
        concat!(
            "@plugin '@tailwindcss/forms';@source inline('{a,b}');@theme  inline{--b-*:initial}\n",
            "@custom-variant dark (&:where(.dark,.dark *));@utility tab-*{a:--value(--b-*)}\n",
            "a{@apply  flex  grid-cols-[1fr,2fr]\n content-['x'] mt-1!;@variant dark{b:c}}",
        ),
        concat!(
            "@plugin \"@tailwindcss/forms\";\n@source inline(\"{a,b}\");\n",
            "@theme inline {\n  --b-*: initial;\n}\n",
            "@custom-variant dark (&:where(.dark, .dark *));\n",
            "@utility tab-* {\n  a: --value(--b-*);\n}\n",
            "a {\n  @apply flex grid-cols-[1fr,2fr] content-['x'] mt-1!;\n",
            "  @variant dark {\n    b: c;\n  }\n}\n",
        ),
    );
}

#[test]
fn comments_keep_their_text_and_place() {
    formats(
        "/* a */ b{/* c */d:e; /* f */\n/* g\n   h */\n\ni:j /* k */}\n.l /* m */ .n{}",
        concat!(
            "/* a */\nb {\n  /* c */\n  d: e; /* f */\n  /* g\n   h */\n\n",
            "  i: j; /* k */\n}\n.l /* m */ .n {\n}\n",
        ),
    );
}

#[test]
fn nothing_changes_after_an_off_marker() {
    formats(
        "/* prettier-ignore */\na{b:c;\n d:e}\nf{/* biome-ignore format: aligned */\ng:  h;i:  j}",
        concat!(
            "/* prettier-ignore */\na{b:c;\n d:e}\n",
            "f {\n  /* biome-ignore format: aligned */\n  g:  h;\n  i: j;\n}\n",
        ),
    );
}

#[test]
fn css_that_is_broken_is_refused() {
    is_refused("a{b:c", "a block is not closed");
    is_refused("a{b:c}}", "a closing brace has no opening one");
    is_refused("a{b:(c}", "a bracket is not closed");
    is_refused("a{b:'c\n'}", "a string is not closed");
    is_refused("a{} /* b", "a comment is not closed");
    is_refused("a{b}", "a declaration has no colon");
    is_refused("a{b c:d}", "a declaration's name is not a name");
    is_refused("a{};b{}", "a semicolon outside a block");
    is_refused("<!-- a{} -->", "don't make a comment in CSS");
    is_refused("{{ a }}", "it is a template");
}

#[test]
fn hostile_input_ends_in_time() {
    let count = 100_000;
    let start = Instant::now();
    for source in [
        "a{".repeat(count),
        "a{b:".to_owned() + &"(".repeat(count),
        "a{b:".to_owned() + &"f(".repeat(count) + &")".repeat(count) + "}",
        "a:not(".repeat(count) + &")".repeat(count) + "{}",
        "a{--b:".to_owned() + &"{".repeat(count) + &"}".repeat(count) + "}",
        "@media ".to_owned() + &"(".repeat(count) + &")".repeat(count) + "{}",
        "a{b:".to_owned() + &"c ".repeat(count) + "}",
        "a{b:".to_owned() + &"c,".repeat(count) + "}",
        "a,".repeat(count) + "a{}",
        "a ".repeat(count) + "{}",
        "[a=b".repeat(count),
        "/*a*/".repeat(count),
        "url(".repeat(count),
        "a{b:".to_owned() + &"url(".repeat(count) + "}",
        "--a".repeat(count) + ":b",
        "\\".repeat(count),
        ";".repeat(count),
        "a{}".repeat(count),
    ] {
        let _ = format_file("a.css", &source);
    }
    assert!(start.elapsed().as_secs() < 20);
}
