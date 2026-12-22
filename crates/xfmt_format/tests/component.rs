#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

#[track_caller]
fn stays(file: &str, source: &str) {
    file_formats(file, source, source);
}

#[test]
fn svelte_scripts_are_indented_one_level() {
    file_formats(
        "a.svelte",
        "<script module>\n\texport const   prerender=true\n</script>\n\n<script lang=\"ts\">\n/**\n * Doc.\n */\nlet {a}:{a:number}=$props()\n\n\n$: double = a*2\nif (a) {\nf()\n}\n</script>\n<p   >{ a }</p>\n",
        "<script module>\n  export const prerender = true;\n</script>\n\n<script lang=\"ts\">\n  /**\n   * Doc.\n   */\n  let { a }: { a: number } = $props();\n\n  $: double = a * 2;\n  if (a) {\n    f();\n  }\n</script>\n<p   >{ a }</p>\n",
    );
}

#[test]
fn vue_scripts_are_not_indented() {
    file_formats(
        "a.vue",
        "<script>\n  export default {name:'a'}\n</script>\n\n<script setup lang=\"tsx\">\n  const a = <b   >x</b>\n</script>\n\n<template>\n  <p   >{{ a }}</p>\n</template>\n",
        "<script>\nexport default { name: \"a\" };\n</script>\n\n<script setup lang=\"tsx\">\nconst a = <b>x</b>;\n</script>\n\n<template>\n  <p   >{{ a }}</p>\n</template>\n",
    );
}

#[test]
fn the_line_width_includes_the_indentation() {
    let call = |length: usize| format!("call({}, second);", "a".repeat(length));
    let fits = format!("  {}\n", call(100 - 2 - "call(, second);".len()));
    stays("a.svelte", &format!("<script>\n{fits}</script>\n"));
    let long = call(101 - 2 - "call(, second);".len());
    let formatted = format_file("a.svelte", &format!("<script>\n{long}\n</script>\n")).unwrap();
    assert!(formatted.contains("  call(\n    aaa"), "{formatted}");
}

#[test]
fn a_long_typed_pattern_breaks_before_its_type() {
    let pattern = "let {\n  id,\n  value = $bindable(\"\"),\n}: { id: string; value?: string; available: string[] | undefined; b: 1 } = $props();\n";
    stays(
        "a.vue",
        &format!("<script lang=\"ts\">\n{pattern}</script>\n"),
    );
}

#[test]
fn a_script_on_one_line_gets_lines_of_its_own() {
    file_formats(
        "a.svelte",
        "<script>let a=1</script><p>{a}</p>",
        "<script>\n  let a = 1;\n</script><p>{a}</p>",
    );
}

#[test]
fn text_inside_templates_and_ignored_code_never_moves() {
    file_formats(
        "a.svelte",
        "<script>\nconst a = `x\n\ty ${ b }\n   z`\n// prettier-ignore\nconst m = [1,0,\n  0,1]\n</script>\n",
        "<script>\n  const a = `x\n\ty ${b}\n   z`;\n  // prettier-ignore\n  const m = [1,0,\n  0,1]\n</script>\n",
    );
}

#[test]
fn scripts_in_other_languages_and_empty_scripts_are_left_alone() {
    for source in [
        "<script lang=\"coffee\">\na  =  1\n</script>\n",
        "<script type=\"application/ld+json\">\n{ \"a\":1 }\n</script>\n",
        "<script src=\"./a.js\">a  =  1</script>\n",
        "<script src=\"./a.js\"></script>\n",
        "<script></script>\n",
        "<script>\n\n</script>\n",
    ] {
        stays("a.svelte", source);
        stays("a.vue", source);
    }
    stays(
        "a.vue",
        "<script src=\"./a.ts\" />\n<template></template>\n",
    );
}

#[test]
fn only_top_level_scripts_are_code() {
    for source in [
        "<!-- <script>a  =  1</script> -->\n",
        "{@html \"<script>a  =  1</script>\"}\n",
        "{@html `<script>${`a  =  1`}</script>`}\n",
        "{#if a}\n<script>a  =  1</script>\n{/if}\n",
        "<svelte:head><script>a  =  1</script></svelte:head>\n",
        "<p title=\"<script>\">a  =  1</p>\n",
        "<p title={\"}<script>\"} {...a} // <script>\n>a  =  1</p>\n",
        "<Style><script>a  =  1</script></Style>\n",
        "<style>a::before { content: \"<script>\"; }</style>\n",
    ] {
        stays("a.svelte", source);
    }
    for source in [
        "<!-- <script>a  =  1</script> -->\n",
        "<template><script>a  =  1</script></template>\n",
        "<template>{{ \"</template><script>\" }}a  =  1</template>\n",
        "<template><template #a>b</template><script>a  =  1</script></template>\n",
        "<template lang=\"pug\">\np <script>a  =  1\n</template>\n",
        "<docs><script>a  =  1</script></docs>\n",
    ] {
        stays("a.vue", source);
    }
}

#[test]
fn markup_around_a_script_does_not_hide_it() {
    let script = "<script>\n\ta  =  1\n</script>\n";
    for markup in [
        "<p a={b > c} d='{e ? \">\" : \"}\"}' on:click={() => { f(`}`) }}>it's</p>\n",
        "<br><img src=a.png><input disabled/>\n",
        "<ul><li>a<li>b</ul>\n",
        "{#each a as { b }, i (b)}{/* } */ b}{:else}{/each}\n",
        "{#snippet a(b)}<p>a < b</p>{/snippet}\n<!DOCTYPE html>\n",
    ] {
        let expected = format!("{markup}<script>\n  a = 1;\n</script>\n");
        file_formats("a.svelte", &format!("{markup}{script}"), &expected);
    }
    for markup in [
        "<template><p :a=\"b > c\" @d='e = \"<script>\"'>{{ f < g }} { {{</p><br></template>\n",
        "<template><template #a><b/></template></template>\n<i18n>{ \"a\": \"<b>\" }</i18n>\n",
    ] {
        let expected = format!("{markup}<script>\na = 1;\n</script>\n");
        file_formats("a.vue", &format!("{markup}{script}"), &expected);
    }
}

#[test]
fn a_closing_tag_ends_the_script_even_inside_a_string() {
    for file in ["a.svelte", "a.vue"] {
        let source = "<script>\nconst a = \"</script>\";\n</script>\n";
        assert!(format_file(file, source).is_err());
        let commented = "<script>\na  =  1 // </script>\n<p></p>\n";
        let formatted = format_file(file, commented).unwrap();
        assert!(formatted.contains("a = 1; //\n</script>\n<p></p>\n"));
    }
    let source = "<script lang=\"tsx\">\nconst a = <script>b</ script>;\n</script>\n";
    let problem = format_file("a.vue", source).unwrap_err();
    assert_eq!(problem.reason, "formatting would end this script early");
}

#[test]
fn windows_line_endings_are_kept_in_the_whole_file() {
    file_formats(
        "a.svelte",
        "<script>\r\na  =  `b\r\nc`\r\n</script>\r\n<p>\r\n</p>\r\n",
        "<script>\r\n  a = `b\r\nc`;\r\n</script>\r\n<p>\r\n</p>\r\n",
    );
}

#[test]
fn a_problem_is_reported_where_it_is() {
    for (file, source, found) in [
        ("a.svelte", "<p></p>\n<script>\na = ;\n</script>\n", ";"),
        ("a.vue", "<script>\r\nb\r\na = ;\r\n</script>\r\n", ";"),
        ("a.svelte", "<p>\n<script>a</script>\n", "<p>"),
        ("a.svelte", "<p></p>\n</div>\n", "</div>"),
        ("a.svelte", "a\n{/if}\n", "{/if}"),
        ("a.vue", "a\n<script>\nb\n", "<script>"),
        (
            "a.vue",
            "<script>a</script><script>b</script>\n<script >c</script>",
            "<script >",
        ),
    ] {
        let problem = format_file(file, source).unwrap_err();
        assert!(source[problem.offset..].starts_with(found), "{source}");
    }
}

#[test]
fn hostile_markup_takes_linear_time() {
    for part in [
        "<",
        "{",
        "{{",
        "<a ",
        "<a>",
        "</a",
        "<!--",
        "<!",
        "<a b=\"",
        "<a b={",
        "{#if a}",
        "{'",
        "{`${",
        "{a /",
        "<script>",
        "</script ",
        "<script></script",
        "<style>",
        "<template>",
    ] {
        let source = part.repeat(200_000);
        for file in ["a.svelte", "a.vue"] {
            let start = Instant::now();
            let _ = format_file(file, &source);
            assert!(start.elapsed() < Duration::from_secs(5), "{file}: {part}");
        }
    }
}

#[test]
fn every_prefix_of_a_component_is_read_without_failing() {
    let source = "<!-- a --><script lang='ts' b={c}>\nf(`${1}`);\n</script >{#if a}<p a=\"{b}\" c=d/e {...f}>{{ g }}</p>{/if}<br/><style src=x></style>\n";
    for end in 0..source.len() {
        for file in ["a.svelte", "a.vue"] {
            let _ = format_file(file, &source[..end]);
        }
    }
}
