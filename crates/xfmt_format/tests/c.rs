#![allow(clippy::unwrap_used)]

mod common;

use common::{file_formats, format_file};

#[track_caller]
fn c(source: &str, expected: &str) {
    file_formats("a.c", source, expected);
}

#[track_caller]
fn cpp(source: &str, expected: &str) {
    file_formats("a.cc", source, expected);
}

#[test]
fn operators_casts_and_pointers_are_spaced_by_what_they_do() {
    c(
        "int  f( char*a,int * const b ){\n  x=a*b+-c ; y = ( int )*p&~q; *p++ = & z; return ! x ;}",
        "int f(char *a, int *const b) {\n    x = a * b + -c;\n    y = (int)*p & ~q;\n    *p++ = &z;\n    return !x;\n}\n",
    );
    c(
        "void f(void) { T * a = b [ 1 ] -> c . d ; int ( * g ) ( int ) ; }",
        "void f(void) {\n    T *a = b[1]->c.d;\n    int (*g)(int);\n}\n",
    );
}

#[test]
fn templates_and_shifts_are_told_apart() {
    cpp(
        "std::map<int,std::vector<T*>>  m ;\nint x=a>>b ;\nbool y = a<b && c>d ;",
        "std::map<int, std::vector<T *>> m;\nint x = a >> b;\nbool y = a < b && c > d;\n",
    );
    cpp(
        "template<class T,int N=3>T  f( T&&a );",
        "template <class T, int N = 3>\nT f(T &&a);\n",
    );
}

#[test]
fn short_functions_share_a_line_and_control_blocks_never_do() {
    c(
        "int f(void)\n{\n  return 1;\n}\nvoid g(void) {\n}",
        "int f(void) { return 1; }\nvoid g(void) {}\n",
    );
    c(
        "void f(void) { if (a) { b; } else if (c) d; else { e; } while(1); }",
        "void f(void) {\n    if (a) {\n        b;\n    } else if (c)\n        d;\n    else {\n        e;\n    }\n    while (1)\n        ;\n}\n",
    );
}

#[test]
fn case_labels_stay_at_the_level_of_their_switch() {
    c(
        "void f(int a) { switch(a){ case 1: b; break; case 2: { c; } break; default: d; } out: e; }",
        "void f(int a) {\n    switch (a) {\n    case 1:\n        b;\n        break;\n    case 2: {\n        c;\n    } break;\n    default:\n        d;\n    }\nout:\n    e;\n}\n",
    );
}

#[test]
fn long_calls_break_after_the_bracket_and_not_deep_inside_the_line() {
    c(
        "void f(void) { some_function_name(first_argument_value, second_argument_value, third_argument_value, the_last_one); }",
        "void f(void) {\n    some_function_name(\n        first_argument_value, second_argument_value, third_argument_value, the_last_one\n    );\n}\n",
    );
    c(
        "void f(void) { if (first_condition_that_is_long(a, b) && second_condition_that_is_long(c, d) || third_condition(e, f)) g(); }",
        "void f(void) {\n    if (first_condition_that_is_long(a, b) && second_condition_that_is_long(c, d)\n        || third_condition(e, f))\n        g();\n}\n",
    );
}

#[test]
fn long_number_tables_fill_their_lines() {
    let numbers = ["0x10"; 40].join(",");
    let row = ["0x10"; 16].join(", ");
    let last = ["0x10"; 8].join(", ");
    c(
        &format!("int t[] = {{{numbers}}};"),
        &format!("int t[] = {{\n    {row},\n    {row},\n    {last}\n}};\n"),
    );
}

#[test]
fn a_trailing_comma_keeps_a_list_on_several_lines() {
    c("enum { A, B, };", "enum {\n    A,\n    B,\n};\n");
    c(
        "struct s x = {.a=1,.b={2,3}};",
        "struct s x = {.a = 1, .b = {2, 3}};\n",
    );
}

#[test]
fn comments_keep_their_place_and_trailing_ones_line_up() {
    c(
        "int a; //one\nint bcd; /* two */\n\n  /* a\n   * b\n   */\nint e;",
        "int a;   // one\nint bcd; /* two */\n\n/* a\n * b\n */\nint e;\n",
    );
    c(
        "void f(void) {\n  g(a, // first\n    b);\n  // last\n}",
        "void f(void) {\n    g(\n        a, // first\n        b\n    );\n    // last\n}\n",
    );
}

#[test]
fn directives_start_at_the_margin_and_macro_bodies_are_kept() {
    c(
        "  #  define  F( a,b )   a+  b \\\n     + c\n#if  defined( A )&&B>1\n# include<a.h>   // why\n#endif",
        "#define F(a, b)   a+  b \\\n     + c\n#if defined(A) && B > 1\n#include <a.h> // why\n#endif\n",
    );
    c(
        "#define A (x)\n#define B(x) (x)\n",
        "#define A (x)\n#define B(x) (x)\n",
    );
    c(
        "#if __has_include(<a/b.h>)\n#endif",
        "#if __has_include(<a/b.h>)\n#endif\n",
    );
}

#[test]
fn includes_keep_their_order() {
    let source = "#include \"z.h\"\n#include <b.h>\n#include <a.h>\n";
    c(source, source);
}

#[test]
fn conditionals_may_split_statements_and_braces() {
    c(
        "void f(void) {\n#ifdef A\n if (a) {\n#else\n if (b) {\n#endif\n c;\n }\n}",
        "void f(void) {\n#ifdef A\n    if (a) {\n#else\n    if (b) {\n#endif\n        c;\n    }\n}\n",
    );
    c(
        "int x = a\n#ifdef B\n + b\n#endif\n ;",
        "int x = a\n#ifdef B\n    + b\n#endif\n    ;\n",
    );
}

#[test]
fn code_that_is_never_compiled_is_kept() {
    let source = "#if 0\n  don't { touch (\n#endif\nint x;\n";
    c(source, source);
}

#[test]
fn switched_off_code_is_kept_up_to_the_line_that_closes_its_brackets() {
    c(
        "int  a;\n// clang-format off\nint  b[] = { 1,\n   2 };\n// clang-format on\nint  c;",
        "int a;\n// clang-format off\nint  b[] = { 1,\n   2 };\n// clang-format on\nint c;\n",
    );
    c(
        "// clang-format off\nvoid  f( void ) {\n// clang-format on\n  a  ;\n}\nint  c;",
        "// clang-format off\nvoid  f( void ) {\n// clang-format on\n  a  ;\n}\nint c;\n",
    );
}

#[test]
fn macros_without_a_semicolon_end_their_line() {
    c(
        "DEFINE_THING(a)\nDEFINE_THING(b)\nint  x;",
        "DEFINE_THING(a)\nDEFINE_THING(b)\nint x;\n",
    );
}

#[test]
fn constraints_take_their_own_line() {
    cpp(
        "template<class T>requires A<T>&&B<T> T f(T*a);",
        "template <class T>\n    requires A<T> && B<T>\nT f(T *a);\n",
    );
    cpp(
        "template<class T>concept C=requires(T a){typename T::x;{a.f()}->D;};",
        "template <class T>\nconcept C = requires(T a) {\n    typename T::x;\n    {a.f()} -> D;\n};\n",
    );
}

#[test]
fn a_space_between_two_hashes_stays() {
    c("# #elif a\n", "# #elif a\n");
}

#[test]
fn a_number_after_a_hash_is_kept_whole() {
    c("#5. a\n", "#5. a\n");
    c("# 5 \"a.h\" 2\n", "# 5 \"a.h\" 2\n");
}

#[test]
fn a_macro_does_not_end_its_line_before_an_operator() {
    c("DEBUG\n  || b;\n", "DEBUG || b;\n");
}

#[test]
fn a_macro_ends_a_definition_above_a_comment_on_a_directive() {
    cpp(
        "struct A {\n  void f(void*p) FORWARD0(g, p)\n  // Why\n  #if B\n  int b;\n  #endif\n};\n",
        "struct A {\n    void f(void *p) FORWARD0(g, p)\n// Why\n#if B\n    int b;\n#endif\n};\n",
    );
}

#[test]
fn a_byte_order_mark_stays_first() {
    c("\u{feff}int  a;", "\u{feff}int a;\n");
}

#[test]
fn a_shift_is_never_split_and_brackets_that_touch_never_part() {
    cpp(
        "std::istream& operator>>(std::istream&a,T&b);",
        "std::istream &operator>>(std::istream &a, T &b);\n",
    );
    cpp("A<B<C> > a;", "A<B<C> > a;\n");
}

#[test]
fn literal_suffixes_stay_on_their_literal() {
    cpp("auto a = \"x\"s;\n", "auto a = \"x\"s;\n");
    c("p(\"%\"PRIu64\"\\n\");", "p(\"%\" PRIu64 \"\\n\");\n");
}

#[test]
fn headers_are_read_as_cpp() {
    file_formats(
        "a.h",
        "class A{public:int  x;};",
        "class A {\npublic:\n    int x;\n};\n",
    );
}

#[test]
fn code_that_is_not_understood_is_refused_with_a_reason() {
    let refuses = |source: &str, offset: usize| {
        let problem = format_file("a.c", source).unwrap_err();
        assert_eq!(problem.offset, offset, "{source}: {problem}");
    };
    refuses("int f(void) {", 12);
    refuses("int f(void) }", 12);
    refuses("int a = (1];", 10);
    refuses("char *a = \"b;\n", 10);
    refuses("int a; /* b", 7);
    refuses("@interface A", 0);
    refuses("int a<:3:>;", 5);
    refuses("int a;\n<<<<<<< HEAD\nint b;\n", 7);
}
