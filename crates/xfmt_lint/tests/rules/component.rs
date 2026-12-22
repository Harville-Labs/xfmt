use crate::support::{assert_rule, findings, lint};

#[test]
fn rules_apply_to_every_script_with_positions_in_the_file() {
    let source = "<script module lang=\"ts\">\n  const a: any = 1;\n</script>\n\n<p>console.log(1) // text</p>\n<script lang=\"ts\">\n  // Note.\n  console.log(a);\n</script>\n";
    let expected = [("untyped-escape", 2), ("comment", 7), ("debug", 8)];
    assert_eq!(lint("a.svelte", source), expected);
    let offsets = findings("a.svelte", source);
    assert!(source[offsets[1].offset..].starts_with("// Note."));
}

#[test]
fn markup_styles_and_other_languages_are_not_code() {
    for source in [
        "<!-- <script>var a = 1;</script> -->\n<p>var a == b // c</p>\n",
        "<script lang=\"coffee\">\n// a\n</script>\n",
        "<style>/* a */</style>\n",
    ] {
        assert_eq!(lint("a.svelte", source), []);
        assert_eq!(lint("a.vue", source), []);
    }
}

#[test]
fn nesting_counts_from_the_script() {
    assert_rule(
        "a.svelte",
        "nesting",
        4,
        "{#if a}{#if b}{/if}{/if}\n<script>\n  if (a) { for (;;) { while (b) { try {\n    if (c) { d(); }\n  } finally { e(); } } } }\n</script>\n",
        "{#if a}{#if b}{#if c}{#if d}{#if e}<p></p>{/if}{/if}{/if}{/if}{/if}\n<script>\n  if (a) { f(); }\n</script>\n",
    );
}

#[test]
fn an_import_used_in_svelte_markup_or_as_a_store_is_used() {
    let script =
        |rest: &str| format!("<script>\n  import {{ item }} from \"b\";\n</script>\n{rest}");
    let unused = script("<Item /><p>items</p>\n");
    assert_eq!(lint("a.svelte", &unused), [("unused-import", 2)]);
    for rest in [
        "<item.a />",
        "<p>{$item}</p>",
        "<p use:item></p>",
        "<p {item}></p>",
        "<script module>item();</script>",
    ] {
        assert_eq!(lint("a.svelte", &script(rest)), [], "{rest}");
    }
    let store = "<script>\n  import { item } from \"b\";\n  f($item);\n</script>\n";
    assert_eq!(lint("a.svelte", store), []);
}

#[test]
fn an_import_used_in_a_vue_template_under_any_spelling_is_used() {
    let script = |rest: &str| {
        format!(
            "<script setup>\nimport MyItem from \"b\";\nimport vFocus from \"c\";\n</script>\n{rest}"
        )
    };
    let unused = script("<template><item /></template>\n");
    assert_eq!(
        lint("a.vue", &unused),
        [("unused-import", 2), ("unused-import", 3)]
    );
    for rest in [
        "<template><my-item v-focus /></template>",
        "<template><myItem v-focus.lazy /></template>",
        "<template><MyItem v-focus:a /></template>",
        "<template src=\"./a.html\" />",
    ] {
        assert_eq!(lint("a.vue", &script(rest)), [], "{rest}");
    }
}

#[test]
fn prefer_const_is_silent_when_the_markup_or_a_parent_may_write() {
    assert_rule(
        "a.svelte",
        "prefer-const",
        2,
        "<script>\n  let a = 1;\n  f(a);\n</script>\n",
        "<script>\n  let a = 1;\n  let b = $state(2);\n  let c = 3;\n  export { c as class };\n  export let d = 4;\n  let e = $derived(b);\n  let g = $derived.by(() => b);\n  f(e, g);\n</script>\n<button on:click={() => a++}></button><input bind:value={b} />\n",
    );
}

#[test]
fn framework_comments_are_told_apart() {
    assert_rule(
        "a.svelte",
        "suppression",
        2,
        "<script>\n  // svelte-ignore state_referenced_locally\n  f();\n</script>\n",
        "<!-- svelte-ignore a11y_autofocus -->\n<script>\n  f();\n</script>\n",
    );
    let source = "<script setup lang=\"ts\">\ndefineProps<A & /* @vue-ignore */ B>();\n</script>\n";
    assert_eq!(lint("a.vue", source), []);
}
