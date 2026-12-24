#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.svelte", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[test]
fn parts_keep_their_order_with_an_empty_line_between_them() {
    formats(
        "<!-- about -->\n<script module>let a=1</script><script>let b=1</script>\n<!-- #endregion -->\n<p>x</p>\n\n\n\n<style>p{color:RED}</style>",
        "<!-- about -->\n<script module>\nlet a = 1;\n</script>\n\n<script>\nlet b = 1;\n</script>\n<!-- #endregion -->\n\n<p>x</p>\n\n<style>\np {\n  color: RED;\n}\n</style>\n",
    );
    stays(
        "<style>\np {\n  color: red;\n}\n</style>\n\n<p>x</p>\n\n<script>\nlet a = 1;\n</script>\n",
    );
}

#[test]
fn styles_in_other_languages_are_left_alone() {
    for language in ["scss", "less", "stylus"] {
        stays(&format!("<style lang=\"{language}\">a{{b:c}}</style>\n"));
    }
    formats(
        "<style lang='postcss'>a{@apply  b}</style>",
        "<style lang=\"postcss\">\na {\n  @apply b;\n}\n</style>\n",
    );
}

#[test]
fn inline_elements_never_gain_or_lose_the_space_around_them() {
    stays("<p>a<b>b</b>c <i>d</i>{e}{f} {g}</p>\n");
    let long = "word ".repeat(30);
    let formatted = format_file("a.svelte", &format!("<p>{long}x<b>y</b>z</p>")).unwrap();
    assert!(formatted.contains("x<b>y</b>z"), "{formatted}");
}

#[test]
fn text_fills_the_lines_and_never_passes_the_width() {
    let long = "word ".repeat(60);
    let source = format!("<p>\n{long}{{a}} {long}</p>");
    let formatted = format_file("a.svelte", &source).unwrap();
    assert!(formatted.lines().all(|line| line.len() <= 100));
    assert!(formatted.lines().count() < 10);
}

#[test]
fn blocks_keep_the_space_at_their_ends() {
    stays("a{#if b}c{:else if d}e{:else}f{/if}g\n");
    formats(
        "{#if a}\n<p>b</p>{:else}\nc\n\n\nd{/if}",
        "{#if a}\n  <p>b</p>{:else}\n  c d{/if}\n",
    );
    formats("{#if a}\n\n{/if}", "{#if a}\n{/if}\n");
}

#[test]
fn every_kind_of_block_and_tag_formats_its_code() {
    for (source, expected) in [
        (
            "{#each a as {b,c=1},i(b)}{b}{/each}",
            "{#each a as { b, c = 1 }, i (b)}{b}{/each}",
        ),
        (
            "{#each a as string[] as b}{b}{/each}",
            "{#each a as string[] as b}{b}{/each}",
        ),
        (
            "{#each {length:3},i}{i}{/each}",
            "{#each { length: 3 }, i}{i}{/each}",
        ),
        (
            "{#await a then {b}}{b}{:catch c}d{/await}",
            "{#await a then { b }}{b}{:catch c}d{/await}",
        ),
        (
            "{#await a()}b{:then}c{/await}",
            "{#await a()}b{:then}c{/await}",
        ),
        ("{#key a+b}c{/key}", "{#key a + b}c{/key}"),
        (
            "{#snippet a(b:B,c=1)}d{/snippet}",
            "{#snippet a(b: B, c = 1)}d{/snippet}",
        ),
        ("{@render a?.(b,c)}", "{@render a?.(b, c)}"),
        ("{@html   a}", "{@html a}"),
        ("{#if a}{@const b=c}{/if}", "{#if a}{@const b = c}{/if}"),
        ("{#if a}{const b=c}{/if}", "{#if a}{const b = c}{/if}"),
        ("{@debug a,b}", "{@debug a, b}"),
        ("{a?'b':\"it's\"}", "{a ? \"b\" : \"it's\"}"),
        ("{(a,b)}", "{(a, b)}"),
        ("{a // b\n}", "{a // b}"),
    ] {
        if source.contains("//") {
            assert!(format_file("a.svelte", source).unwrap().contains("// b\n}"));
        } else {
            formats(source, &format!("{expected}\n"));
        }
    }
}

#[test]
fn attributes_get_double_quotes_and_short_forms() {
    formats(
        "<A a={a} b='c' d=e f=\"{g}\" bind:h={h} class:i={i} style:j={j} bind:k={k.l} {...m} n='\"' on:o|p={q}   />",
        "<A {a} b=\"c\" d=\"e\" f={g} bind:h class:i style:j bind:k={k.l} {...m} n='\"' on:o|p={q} />\n",
    );
    formats(
        "<p class='  a   b\n c {d?\"e\":\"f\"}  g '>x</p>",
        "<p\n  class=\"  a b\n c {d ? 'e' : 'f'}  g\"\n>\n  x\n</p>\n",
    );
    stays("<A class=\"a  b \" />\n");
}

#[test]
fn comments_in_tags_stay_where_they_are() {
    formats(
        "<p\n// a > b\nc /* d */ e>x</p>",
        "<p\n  // a > b\n  c\n  /* d */\n  e\n>\n  x\n</p>\n",
    );
    formats("<A b // c\n/>", "<A\n  b\n  // c\n/>\n");
}

#[test]
fn preformatted_text_is_never_touched() {
    stays("<pre>\n  a   {b}\n    <b>c</b> \n\t{#if d}  e  {/if}</pre>\n");
    stays("<p>\n  <textarea>  a\tb </textarea>\n</p>\n");
}

#[test]
fn text_that_a_style_keeps_is_never_joined_or_wrapped() {
    let long = "word  ".repeat(30);
    for open in [
        "<p class=\"whitespace-pre-wrap\">",
        "<p class=\"a md:whitespace-pre\">",
        "<p style=\"white-space: pre-line\">",
        "<p class:whitespace-pre-wrap={a}>",
        "<p class=\"b\">",
        "<code>",
    ] {
        let source = format!(
            "{open}<b>{long}x</b> {{c}}\n {{d}}  {long}y</{}>\n<style>\ncode,\n.b {{\n  white-space: pre;\n}}\n</style>\n",
            if open == "<code>" { "code" } else { "p" }
        );
        let formatted = format_file("a.svelte", &source).unwrap();
        assert!(formatted.contains(&format!("{long}x")), "{formatted}");
        assert!(
            formatted.contains(&format!("{{c}}\n {{d}}  {long}y")),
            "{formatted}"
        );
    }
}

#[test]
fn markup_after_an_ignore_comment_keeps_its_layout() {
    formats(
        "<!-- prettier-ignore -->\n<p   a >\nx</p>\n<p   a >x</p>",
        "<!-- prettier-ignore -->\n<p   a >\nx</p>\n<p a>x</p>\n",
    );
    formats(
        "<!-- prettier-ignore-start -->\n<p   a >x</p>\n<b   />\n<!-- prettier-ignore-end -->\n<b   />",
        "<!-- prettier-ignore-start -->\n<p   a >x</p>\n<b   />\n<!-- prettier-ignore-end -->\n<b />\n",
    );
    stays("<!-- prettier-ignore -->\n<script>a  =  1</script>\n");
}

#[test]
fn code_that_is_not_understood_is_copied() {
    stays("<p a={b  c}>{d  e}</p>\n");
    stays("{/* a   b */}\n");
}

#[test]
fn markup_that_cannot_be_read_is_left_alone_with_a_reason() {
    for (source, reason, found) in [
        ("<ul><li>a<li>b</ul>", "this has no closing tag", "<li>b"),
        ("<p>a</br></p>", "this closes nothing", "</br>"),
        ("a{:else}b", "this belongs to no block", "{:else}"),
        ("<p>{a", "this has no `}`", "{a"),
        (
            "a<script>b</script>c",
            "a script or style splits this markup, with no space around it",
            "c",
        ),
    ] {
        let problem = format_file("a.svelte", source).unwrap_err();
        assert_eq!(problem.reason, reason, "{source}");
        assert!(source[problem.offset..].starts_with(found), "{source}");
    }
}

#[test]
fn deep_markup_is_refused_instead_of_overflowing_the_stack() {
    for (open, close) in [("<b>", "</b>"), ("{#if a}", "{/if}"), ("<pre>", "</pre>")] {
        let source = [open.repeat(150), "x".into(), close.repeat(150)].concat();
        assert!(format_file("a.svelte", &source).is_ok());
        let source = [open.repeat(20_000), "x".into(), close.repeat(20_000)].concat();
        let problem = format_file("a.svelte", &source).unwrap_err();
        assert_eq!(problem.reason, "this markup is nested too deeply");
    }
}

#[test]
fn long_markup_takes_linear_time() {
    for part in [
        "<b>a</b>",
        "<p>a</p>",
        "a ",
        "{a}",
        "{a} ",
        "{#if a}b{/if}",
        "<A b={c} {d} />",
        "<!-- a -->",
        "<p class=\"whitespace-pre\"></p>",
        "{a as b as c}",
    ] {
        let source = part.repeat(20_000);
        let start = Instant::now();
        let _ = format_file("a.svelte", &source);
        assert!(start.elapsed() < Duration::from_secs(10), "{part}");
    }
}

#[test]
fn an_element_that_a_class_or_style_puts_in_a_line_gains_no_space() {
    for source in [
        "<div class=\"inline\">a</div><div class=\"inline\">b</div>\n",
        "<div style=\"display: inline\">a</div><div style=\"display: inline\">b</div>\n",
    ] {
        stays(source);
    }
    let styles = "\n<style>\n.tag {\n  display: inline-block;\n}\n</style>\n";
    stays(&format!(
        "<div class=\"tag\">a</div><div class=\"tag\">b</div>\n{styles}"
    ));
}

#[test]
fn space_at_the_end_of_an_element_that_svelte_4_keeps_is_never_added() {
    let link = format!(
        "<a href=\"https://example.com/{}\">{{a}}</a>",
        "x".repeat(80)
    );
    let page = |script: &str, rest: &str| {
        let source = format!("<script>\n{script}\n</script>\n\n<p>b {link}{rest}</p>\n");
        format_file("a.svelte", &source).unwrap()
    };
    assert!(page("export let a;", "{b}").contains("{a}</a\n  >{b}"));
    for (script, rest) in [
        ("export let a;", ""),
        ("export let a;", "<ul></ul>"),
        ("let { a } = $props();", "{b}"),
    ] {
        assert!(
            page(script, rest).contains("{a}\n  </a>"),
            "{script} {rest}"
        );
    }
}
