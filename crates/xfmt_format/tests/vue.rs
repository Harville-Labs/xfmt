#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.vue", source, expected);
}

#[track_caller]
fn template(source: &str, expected: &str) {
    formats(
        &format!("<template>\n{source}\n</template>"),
        &format!("<template>\n{expected}\n</template>\n"),
    );
}

#[test]
fn blocks_keep_their_order_and_empty_lines() {
    formats(
        "<style>a{color:red}</style>\n\n\n<template><p>x</p></template>\n<script>let a=1</script>",
        "<style>\na {\n  color: red;\n}\n</style>\n\n<template><p>x</p></template>\n<script>\nlet a = 1;\n</script>\n",
    );
}

#[test]
fn other_languages_and_custom_blocks_are_left_alone() {
    for block in [
        "<style lang=\"scss\">a{b:c}</style>\n",
        "<template lang=\"pug\">\ndiv\n    p x\n</template>\n",
        "<i18n lang=\"json\">{\"a\":1}</i18n>\n",
        "<docs>\n  # Text\n</docs>\n",
    ] {
        formats(block, block);
    }
}

#[test]
fn space_changes_only_where_no_browser_shows_it() {
    template("<p> a </p><p>b</p>", "  <p>a</p>\n  <p>b</p>");
    template("<b> a </b>", "  <b> a </b>");
    template("<A>a<b>b</b>{{ c }}</A>", "  <A>a<b>b</b>{{ c }}</A>");
    formats(
        "<template>\n<b>a</b> <b>c</b></template>",
        "<template><b>a</b> <b>c</b></template>\n",
    );
    template("<b>a</b>\n<b>c</b>", "  <b>a</b>\n  <b>c</b>");
}

#[test]
fn a_line_breaks_inside_a_tag_where_space_would_show() {
    let name = "x".repeat(70);
    template(
        &format!("<A :first=\"{name}\" b=\"a\">{{{{ value }}}}</A>"),
        &format!("  <A :first=\"{name}\" b=\"a\">{{{{\n    value\n  }}}}</A>"),
    );
    template(
        &format!("<A :first=\"{name}\" second=\"a longer value\">b</A>"),
        &format!("  <A\n    :first=\"{name}\"\n    second=\"a longer value\"\n    >b</A\n  >"),
    );
}

#[test]
fn classes_and_styles_can_make_space_show() {
    template(
        "<div>a<div class=\"sm:inline-flex\"> b </div></div>",
        "  <div>a<div class=\"sm:inline-flex\"> b </div></div>",
    );
    template(
        "<p class=\"whitespace-pre-wrap\"> a </p>",
        "  <p class=\"whitespace-pre-wrap\"> a </p>",
    );
    formats(
        "<template><p>a<li> b </li></p></template>\n<style>\n.x li {\n  display: inline;\n}\n</style>\n",
        "<template>\n  <p>a<li> b </li></p>\n</template>\n<style>\n.x li {\n  display: inline;\n}\n</style>\n",
    );
}

#[test]
fn preformatted_text_is_never_touched() {
    template("<pre>\n a\n   {{b}}</pre>", "  <pre>\n a\n   {{b}}</pre>");
    template("<p v-pre>{{a}}  b</p>", "  <p v-pre>{{a}}  b</p>");
}

#[test]
fn directives_are_formatted_by_what_they_hold() {
    template(
        "<A v-for=\"(a,b) of c\" #item=\"{a,b}\" @x=\"a=1\" @y=\"b($event);\" @z=\"()=>c()\" :d='\"e\"' v-if=\"!(f)\" class=\" g  h \" style=\"color:red;top:0\" i=j k='' />",
        "  <A\n    v-for=\"(a, b) of c\"\n    #item=\"{ a, b }\"\n    @x=\"a = 1\"\n    @y=\"b($event)\"\n    @z=\"() => c()\"\n    :d=\"'e'\"\n    v-if=\"!f\"\n    class=\"g h\"\n    style=\"color: red; top: 0\"\n    i=\"j\"\n    k=\"\"\n  />",
    );
    template(
        "<A @x=\"a(); b()\" />",
        "  <A\n    @x=\"\n      a();\n      b();\n    \"\n  />",
    );
    formats(
        "<script setup lang=\"ts\" generic=\"T extends string|number,U\">\nlet a: T;\n</script>\n",
        "<script setup lang=\"ts\" generic=\"T extends string | number, U\">\nlet a: T;\n</script>\n",
    );
}

#[test]
fn values_that_need_escaping_or_are_not_understood_are_copied() {
    for value in ["a &amp;&amp;b", "a &quot;b", "it('a\\'b')", "a b c(", ""] {
        let source = format!("<A :x=\"{value}\" />");
        template(&source, &format!("  {source}"));
    }
    template("<A :x='`\"`+a' />", "  <A :x='`\"`+a' />");
    template("<p>{{ a b }}</p>", "  <p>{{ a b }}</p>");
    template("<p>{{}}</p>", "  <p>{{}}</p>");
}

#[test]
fn markup_after_an_ignore_comment_keeps_its_layout() {
    template(
        "<!-- prettier-ignore -->\n<p   a = b> x </p><i>b</i>",
        "  <!-- prettier-ignore -->\n  <p   a = b> x </p>\n  <i>b</i>",
    );
    let source = "<!-- prettier-ignore -->\n<script>let a=1</script>\n";
    formats(source, source);
}

#[test]
fn deep_markup_is_refused_instead_of_overflowing_the_stack() {
    let nested = |count: usize| {
        let (open, close) = ("<b>".repeat(count), "</b>".repeat(count));
        format_file("a.vue", &format!("<template>{open}x{close}</template>"))
    };
    assert!(nested(150).is_ok());
    let problem = nested(20_000).unwrap_err();
    assert_eq!(problem.reason, "this markup is nested too deeply");
}

#[test]
fn long_markup_takes_linear_time() {
    for part in [
        "<b>a</b>",
        "<b>a</b> ",
        "<p>a</p>",
        "a<b>c</b>d",
        "{{a}}",
        "{{a}} ",
        "<A v-for=\"a in b\" :c=\"d\" />",
        "<!-- a -->",
    ] {
        let source = format!("<template>{}</template>", part.repeat(20_000));
        let start = Instant::now();
        let _ = format_file("a.vue", &source);
        assert!(start.elapsed() < Duration::from_secs(10), "{part}");
    }
}
