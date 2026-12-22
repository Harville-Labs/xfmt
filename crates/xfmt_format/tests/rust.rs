#![allow(clippy::unwrap_used)]

mod common;

use common::format_file;

fn format(source: &str) -> Result<String, xfmt_format::Unformattable> {
    format_file("a.rs", source)
}

/// Checks one result, and that formatting it again changes nothing.
#[track_caller]
fn formats(source: &str, expected: &str) {
    assert_eq!(format(source).unwrap(), expected, "formatting\n{source}");
    assert_eq!(format(expected).unwrap(), expected, "formatting it again");
}

/// Checks a statement inside a function.
#[track_caller]
fn formats_statement(source: &str, expected: &str) {
    formats(
        &format!("fn f() {{ {source} }}"),
        &format!("fn f() {{\n{expected}}}\n"),
    );
}

#[test]
fn spaces_follow_what_a_token_does() {
    for (source, expected) in [
        ("let x=- 1 ;", "    let x = -1;\n"),
        ("x+=& mut  y [ 0 ] ;", "    x += &mut y[0];\n"),
        (
            "let a : Vec < u8 > = b :: < C > ( ) ? ;",
            "    let a: Vec<u8> = b::<C>()?;\n",
        ),
        ("for i in 0 .. n { }", "    for i in 0..n {}\n"),
        (
            "let r = a<b&&c as u8>>1==0;",
            "    let r = a < b && c as u8 >> 1 == 0;\n",
        ),
        ("let c=move| a,b |a+b;", "    let c = move |a, b| a + b;\n"),
        (
            "'a : loop { break 'a }",
            "    'a: loop {\n        break 'a;\n    }\n",
        ),
        ("S { a , b : 1 , .. c } ;", "    S { a, b: 1, ..c };\n"),
    ] {
        formats_statement(source, expected);
    }
}

#[test]
fn items_take_one_form() {
    for (source, expected) in [
        ("pub ( crate ) struct A ;", "pub(crate) struct A;\n"),
        ("struct A { }", "struct A {}\n"),
        ("struct A(pub u8,);", "struct A(pub u8);\n"),
        (
            "enum A{B=1,C(u8),D{e:u8}}",
            "enum A {\n    B = 1,\n    C(u8),\n    D { e: u8 },\n}\n",
        ),
        ("extern { fn a ( ) ; }", "extern \"C\" {\n    fn a();\n}\n"),
        (
            "fn a ( & self , b : u8 , ) -> u8 { b }",
            "fn a(&self, b: u8) -> u8 {\n    b\n}\n",
        ),
        (
            "impl < T : A+B > C for D < T > where T : E { }",
            "impl<T: A + B> C for D<T> where T: E {}\n",
        ),
        ("type A<T>=B<T>;", "type A<T> = B<T>;\n"),
        (
            "# [ derive ( A , B ) ]\nstruct C;",
            "#[derive(A, B)]\nstruct C;\n",
        ),
        (
            "const A:&'static[u8]=b\"a\";",
            "const A: &'static [u8] = b\"a\";\n",
        ),
    ] {
        formats(source, expected);
    }
}

#[test]
fn imports_and_modules_are_sorted_within_their_group() {
    formats(
        "use b::{d,self,C};\nuse a;\n\nuse z;\nuse c as d;\nmod y;\nmod x;\n",
        "use a;\nuse b::{self, C, d};\n\nuse c as d;\nuse z;\nmod x;\nmod y;\n",
    );
}

#[test]
fn imports_that_share_a_line_are_sorted_too() {
    formats("use b; use a;\nuse c;\n", "use a;\nuse b;\nuse c;\n");
}

#[test]
fn sorted_imports_take_their_comments_along() {
    formats(
        "use c;\nuse b; // beside b\nuse a; // beside a\n",
        "use a; // beside a\nuse b; // beside b\nuse c;\n",
    );
}

#[test]
fn modules_with_macros_from_an_earlier_one_keep_their_order() {
    formats(
        "#[macro_use]\nmod z;\nmod b;\nmod a;\n",
        "#[macro_use]\nmod z;\nmod a;\nmod b;\n",
    );
}

#[test]
fn a_call_that_is_too_long_puts_each_argument_on_a_line() {
    let long =
        "argument_number_one, argument_number_two, argument_number_three, argument_number_four";
    formats_statement(
        &format!("some_function({long}, five);"),
        &format!(
            "    some_function(\n        {},\n        five,\n    );\n",
            long.replace(", ", ",\n        ")
        ),
    );
}

#[test]
fn the_last_argument_opens_on_the_line_of_the_call() {
    formats_statement(
        "spawn(name, move || { work(); more() });",
        "    spawn(name, move || {\n        work();\n        more()\n    });\n",
    );
    formats_statement(
        "Some(Point { first_coordinate: 1000, second_coordinate: 2000, third_coordinate: 3000 })",
        "    Some(Point {\n        first_coordinate: 1000,\n        second_coordinate: 2000,\n        third_coordinate: 3000,\n    })\n",
    );
}

#[test]
fn a_long_chain_puts_each_call_on_a_line() {
    formats_statement(
        "let names = people.iter().filter(|person| person.is_active).map(|person| person.name.clone()).collect();",
        "    let names = people\n        .iter()\n        .filter(|person| person.is_active)\n        .map(|person| person.name.clone())\n        .collect();\n",
    );
}

#[test]
fn arms_lose_braces_they_do_not_need_and_gain_those_they_do() {
    formats_statement(
        "match a { B => { c } D|E if f => { g; } _ => return, }",
        "    match a {\n        B => c,\n        D | E if f => {\n            g;\n        }\n        _ => return,\n    }\n",
    );
}

#[test]
fn blank_lines_are_kept_but_never_more_than_one() {
    formats(
        "\n\nfn a() {\n\n\n    b();\n\n\n    c();\n\n}\n\n\n\nfn d() {}\n",
        "fn a() {\n    b();\n\n    c();\n}\n\nfn d() {}\n",
    );
}

#[test]
fn comments_keep_their_order_and_place() {
    formats(
        "fn a( // one\n b:u8, // two\n /* three */ c:u8)\n{ // four\n  d( ); // five\n   // six\n}\n// seven",
        "fn a(\n    // one\n    b: u8, // two\n    /* three */ c: u8,\n) {\n    // four\n    d(); // five\n    // six\n}\n// seven\n",
    );
}

#[test]
fn a_macro_call_keeps_each_token() {
    formats_statement(
        "foo!(match a { b => { c }, d => { return e } }, |f: G| hhhhhhhhhhhhhhhhhhhhhhhhhh::new(Some(iiiiiiiiiiiiiiiiiiii), j));",
        concat!(
            "    foo!(\n        match a {\n            b => {\n                c\n            },\n",
            "            d => {\n                return e\n            }\n        },\n",
            "        |f: G| hhhhhhhhhhhhhhhhhhhhhhhhhh::new(Some(iiiiiiiiiiiiiiiiiiii), j)\n    );\n",
        ),
    );
    formats(
        "foo!(a, { use c; use b; });\n",
        "foo!(a, {\n    use c;\n    use b;\n});\n",
    );
}

#[test]
fn a_loop_keeps_the_semicolon_that_drops_its_value() {
    formats_statement(
        "let a = { loop { break 5 }; };",
        "    let a = {\n        loop {\n            break 5;\n        };\n    };\n",
    );
    formats_statement("for a in b { c };", "    for a in b {\n        c\n    }\n");
}

#[test]
fn an_async_block_stays_the_body_of_its_closure() {
    formats_statement(
        "let aaaaaaaaaaaaaaaaaaaaaaaaa =\n bbbbbbbbbbbbbbbb.cccccccccccc(|_| async { DDDDDDDDDD::EEEEEEEEEEEEEEEEEEEEE });",
        "    let aaaaaaaaaaaaaaaaaaaaaaaaa =\n        bbbbbbbbbbbbbbbb.cccccccccccc(|_| async { DDDDDDDDDD::EEEEEEEEEEEEEEEEEEEEE });\n",
    );
}

#[test]
fn comments_between_a_head_and_its_body_stay_there() {
    formats(
        "fn a() // one\n{ b }\nimpl C for D\n// two\n{ }\nstruct E where F: G // three\n{ h: u8 }",
        "fn a() // one\n{\n    b\n}\nimpl C for D\n// two\n{}\nstruct E\nwhere\n    F: G, // three\n{\n    h: u8,\n}\n",
    );
}

#[test]
fn comments_between_items_in_a_row_stay_on_their_side_of_the_comma() {
    formats_statement(
        "a(b /* one */, /* two */ c);",
        "    a(b /* one */, /* two */ c);\n",
    );
}

#[test]
fn comments_beside_fields_line_up() {
    formats(
        "struct A {\n    b: u8, // one\n    longer: u8, // two\n}\n",
        "struct A {\n    b: u8,      // one\n    longer: u8, // two\n}\n",
    );
}

#[test]
fn code_marked_with_skip_is_kept_byte_for_byte() {
    formats(
        "#[rustfmt::skip]\nconst A:[u8;4]=[1,0,\n                0,1];\nconst  B:u8=1;\n",
        "#[rustfmt::skip]\nconst A:[u8;4]=[1,0,\n                0,1];\nconst B: u8 = 1;\n",
    );
    let whole = "#![rustfmt::skip]\nfn  a( ){}\n";
    formats(whole, whole);
}

#[test]
fn a_macro_call_that_reads_as_code_is_formatted() {
    formats_statement(
        "println!( \"{} {}\",a , b+c );assert!( matches!(a,B|C) );",
        "    println!(\"{} {}\", a, b + c);\n    assert!(matches!(a, B | C));\n",
    );
    formats_statement("let a = vec!(1,2,);", "    let a = vec![1, 2];\n");
}

#[test]
fn a_macro_call_that_does_not_read_as_code_keeps_its_tokens() {
    for source in [
        "json!({\"a\" : 1})",
        "select! { a  = b => c }",
        "html!(<p>  \"a\" </p>)",
        "quote!( # a   :: b )",
        "m!(a  => b)",
        "m!(a, b ; c)",
    ] {
        formats_statement(&format!("{source};"), &format!("    {source};\n"));
    }
}

#[test]
fn a_comma_in_a_macro_call_is_never_added_or_removed() {
    formats_statement("m!(a, b,);", "    m!(a, b,);\n");
    let long =
        "argument_number_one, argument_number_two, argument_number_three, argument_number_four";
    formats_statement(
        &format!("macro_name!({long}, five);"),
        &format!(
            "    macro_name!(\n        {},\n        five\n    );\n",
            long.replace(", ", ",\n        ")
        ),
    );
}

#[test]
fn the_rules_of_a_macro_are_kept_byte_for_byte() {
    let source = "macro_rules! a {\n  ($b:expr)=>{ $b+1 };\n}\n";
    formats(source, source);
}

#[test]
fn text_inside_strings_never_changes() {
    for source in [
        "    let a = \"b  \n  c\t\\\n     d\";\n",
        "    let a = r##\"b  \"# \n  c\"##;\n",
        "    let a = b'\\'';\n",
    ] {
        formats_statement(source, source);
    }
}

#[test]
fn tokens_that_would_join_stay_apart() {
    formats_statement("let a = 1. ..2.;", "    let a = 1. ..2.;\n");
    formats_statement("let a = - - b;", "    let a = --b;\n");
    formats_statement("let a = & & b;", "    let a = &&b;\n");
}

#[test]
fn windows_line_endings_become_unix_ones() {
    formats("fn a() {\r\n  b();\r\n}\r\n", "fn a() {\n    b();\n}\n");
}

#[test]
fn the_generics_of_an_unsafe_impl_are_indented_by_one_level() {
    formats(
        "unsafe impl<Aliasing: invariant::Aliasing, Alignment: invariant::Alignment, Validity: invariant::Validity> A for B {}",
        "unsafe impl<\n    Aliasing: invariant::Aliasing,\n    Alignment: invariant::Alignment,\n    Validity: invariant::Validity,\n> A for B\n{\n}\n",
    );
}
