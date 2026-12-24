#![allow(clippy::unwrap_used)]

mod support;

use std::process::Command;

use self::support::folder;

const PACKAGE: (&str, &str) = ("package.json", "{\"name\": \"shop\", \"private\": true}\n");
const STYLES: (&str, &str) = ("src/app.css", "@import \"tailwindcss\";\n");
const DESIGN: (&str, &str) = (
    "components.json",
    "{\"tailwind\": {\"css\": \"src/app.css\"}, \"aliases\": {\"ui\": \"$components/ui\"}}\n",
);
const BUTTON: (&str, &str) = (
    "src/components/ui/button.svelte",
    "<button class=\"rounded-md\"><slot /></button>\n",
);
const RULES: [&str; 3] = ["restyled-component", "unknown-class", "dynamic-class"];

/// Runs xfmt and returns the rule and the first name of each finding about classes.
fn check(files: &[(&str, &str)], path: &str) -> Vec<String> {
    let folder = folder(&[&[(".git/HEAD", "")], files].concat());
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(["--check", path])
        .current_dir(folder.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let found = stdout.lines().filter_map(|line| {
        let (_, finding) = line.split_once(' ')?;
        let (rule, message) = finding.split_once(": ")?;
        let names: Vec<_> = message.split('`').skip(1).step_by(2).collect();
        let names = if rule == "unknown-class" {
            &names[..]
        } else {
            &names[..1]
        };
        RULES
            .contains(&rule)
            .then(|| format!("{rule} {}", names.join(" -> ")))
    });
    found.collect()
}

/// Checks a page of a project with Tailwind and nothing else.
fn page(markup: &str) -> Vec<String> {
    check(&[PACKAGE, STYLES, ("src/Page.svelte", markup)], ".")
}

#[test]
fn a_misspelled_utility_variant_or_color_is_unknown() {
    let markup =
        "<p class=\"flex itmes-center hvoer:p-2 bg-gary-100! w-13px p-2.5 text-[11px]\">a</p>\n";
    let expected = [
        "unknown-class itmes-center -> items-center",
        "unknown-class hvoer:p-2 -> hover:p-2",
        "unknown-class bg-gary-100! -> bg-gray-100!",
        "unknown-class w-13px -> w-[13px]",
    ];
    assert_eq!(page(markup), expected);
}

#[test]
fn every_way_to_choose_between_whole_names_is_read() {
    let markup = "<script>\n\tlet { open, size } = $props();\n\tconst tone = $derived(open ? \"flexx\" : \"grid\");\n</script>\n\n<p class={[open && \"blokc\", { \"hiden\": open }, tone]}>a</p>\n<p class=\"p-{size} {open ? 'p-2' : 'text-smm'}\" class:tuncate={open}>b</p>\n";
    let expected = [
        "unknown-class flexx -> flex",
        "unknown-class blokc -> block",
        "unknown-class hiden -> hidden",
        "dynamic-class p-",
        "unknown-class text-smm -> text-sm",
        "unknown-class tuncate -> truncate",
    ];
    assert_eq!(page(markup), expected);
}

#[test]
fn what_the_style_sheets_declare_is_known() {
    let styles = "@import \"tailwindcss\";\n@import \"tw-animate-css\";\n@import \"./more.css\";\n\n@theme {\n  --color-brand: red;\n}\n\n@utility tab-bar {\n  display: flex;\n}\n\n@custom-variant hocus (&:hover, &:focus);\n";
    let markup = "<p class=\"bg-brand/50 hocus:tab-bar notice animate-in local text-brnad\">a</p>\n\n<style>\n.local {\n  color: red;\n}\n</style>\n";
    let files = [
        PACKAGE,
        ("src/app.css", styles),
        ("src/more.css", ".notice {\n  color: red;\n}\n"),
        ("src/Page.svelte", markup),
    ];
    assert_eq!(
        check(&files, "."),
        ["unknown-class text-brnad -> text-brand"]
    );
}

#[test]
fn only_a_clear_slip_is_reported_if_a_package_can_add_classes() {
    let styles = "@import \"tailwindcss\";\n@plugin \"@acme/forms\";\n";
    let markup = "<p class=\"text-fg form-field items-centre itemz-center\">a</p>\n";
    let files = [
        PACKAGE,
        ("src/app.css", styles),
        ("src/Page.svelte", markup),
    ];
    let expected = [
        "unknown-class items-centre -> items-center",
        "unknown-class itemz-center -> items-center",
    ];
    assert_eq!(check(&files, "."), expected);
}

#[test]
fn a_class_that_other_code_looks_for_is_left_alone() {
    let files = [
        PACKAGE,
        STYLES,
        ("src/Page.svelte", "<p class=\"js-anchor\">a</p>\n"),
        ("src/main.ts", "document.querySelector(\".js-anchor\");\n"),
    ];
    assert!(check(&files, ".").is_empty());
}

#[test]
fn a_project_without_tailwind_4_is_left_alone() {
    let page = (
        "src/Page.svelte",
        "<p class=\"itmes-center p-{size}\">a</p>\n",
    );
    let old = ("src/app.css", "@tailwind base;\n@tailwind utilities;\n");
    assert!(check(&[PACKAGE, page], ".").is_empty());
    assert!(check(&[PACKAGE, old, page], ".").is_empty());
    let elsewhere = [
        ("web/package.json", "{}\n"),
        ("web/app.css", "@import \"tailwindcss\";\n"),
        PACKAGE,
        page,
    ];
    assert!(check(&elsewhere, ".").is_empty());
}

#[test]
fn a_component_of_the_design_system_keeps_its_look() {
    let markup = "<script>\n\timport Button from \"$components/ui/button.svelte\";\n\timport Card from \"./Card.svelte\";\n</script>\n\n<Button class=\"mt-2 w-full gap-2 hover:bg-red-500 text-sm\">a</Button>\n<Card class=\"bg-red-500\" />\n";
    let files = [
        PACKAGE,
        STYLES,
        DESIGN,
        BUTTON,
        ("src/Page.svelte", markup),
        ("src/Card.svelte", "<p>a</p>\n"),
    ];
    let expected = [
        "restyled-component gap-2",
        "restyled-component hover:bg-red-500",
        "restyled-component text-sm",
    ];
    assert_eq!(check(&files, "."), expected);
    assert_eq!(check(&files, "src/Page.svelte"), expected);
}

#[test]
fn jsx_is_read_too() {
    let page = "import { Button } from \"@acme/ui\";\n\nexport function Page({ open, tone }: Props) {\n  return (\n    <Button className={cn(\"mt-2 p-3\", open && \"flexx\", `bg-${tone}`)} disabled={1 < 2}>\n      a\n    </Button>\n  );\n}\n";
    let package = "{\"private\": true, \"dependencies\": {\"@acme/ui\": \"1.0.0\"}}\n";
    let files = [
        ("package.json", package),
        STYLES,
        ("src/page.tsx", page),
        ("xfmt.toml", "[design]\ncomponents = [\"@acme/ui\"]\n"),
    ];
    let expected = [
        "restyled-component p-3",
        "unknown-class flexx -> flex",
        "dynamic-class bg-",
    ];
    assert_eq!(check(&files, "."), expected);
}

#[test]
fn vue_is_read_too() {
    let page = "<script setup>\nimport { AppButton } from \"@/components/ui/button\";\n</script>\n\n<template>\n  <app-button class=\"mt-2 p-3\" :class=\"[open ? 'flexx' : 'grid', `bg-${tone}`]\" />\n</template>\n";
    let design = "{\"aliases\": {\"components\": \"@/components\"}}\n";
    let files = [
        PACKAGE,
        STYLES,
        ("components.json", design),
        (
            "src/components/ui/button/index.ts",
            "export const AppButton = 1;\n",
        ),
        ("src/Page.vue", page),
    ];
    let expected = [
        "restyled-component p-3",
        "unknown-class flexx -> flex",
        "dynamic-class bg-",
    ];
    assert_eq!(check(&files, "."), expected);
}

#[test]
fn the_settings_add_components_and_classes() {
    let markup = "<script>\n\timport Tile from \"../parts/Tile.svelte\";\n</script>\n\n<Tile class=\"p-2 legal-page legal-note other-note\" />\n";
    let settings = "[design]\ncomponents = [\"/parts/\"]\nclasses = [\"legal-*\"]\n";
    let files = [
        PACKAGE,
        STYLES,
        ("src/Page.svelte", markup),
        ("parts/Tile.svelte", "<p>a</p>\n"),
        ("xfmt.toml", settings),
    ];
    let expected = ["restyled-component p-2", "unknown-class other-note"];
    assert_eq!(check(&files, "."), expected);
}

#[test]
fn a_mistake_in_the_settings_says_what_to_write() {
    for (settings, expected) in [
        ("components = [\"src/ui\"]", "such as `/src/components/ui/`"),
        ("classes = [\"hover:note\"]", "such as `prose` or `prose-*`"),
    ] {
        let folder = folder(&[("xfmt.toml", &*format!("[design]\n{settings}\n"))]);
        let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
            .args(["--check", "."])
            .current_dir(folder.path())
            .output()
            .unwrap();
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(errors.contains(expected), "{errors}");
    }
}

#[test]
fn a_component_without_imports_is_checked_on_its_own() {
    let files = [
        PACKAGE,
        ("src/app.css", "@import \"tailwindcss\";\n"),
        ("src/Page.svelte", "<p class=\"tuncate\">a</p>\n"),
    ];
    let expected = ["unknown-class tuncate -> truncate"];
    assert_eq!(check(&files, "src/Page.svelte"), expected);
}

#[test]
fn a_rule_for_one_class_of_tailwind_does_not_allow_others_built_at_runtime() {
    let styles = "@import \"tailwindcss\";\n\n@media print {\n  .bg-red-500 {\n    color: black;\n  }\n\n  .tone-red {\n    color: red;\n  }\n}\n";
    let files = [
        PACKAGE,
        ("src/app.css", styles),
        ("src/Page.svelte", "<p class=\"bg-{a} tone-{a}\">a</p>\n"),
        (
            "src/page.test.ts",
            "expect(page.querySelector(\".bg-red-500\")).toBeNull();\n",
        ),
    ];
    assert_eq!(check(&files, "."), ["dynamic-class bg-"]);
}

#[test]
fn a_component_that_hands_on_its_classes_keeps_the_look_too() {
    let wrapper = "<script>\n\timport Button from \"$components/ui/button.svelte\";\n\tlet { class: className, ...rest } = $props();\n</script>\n\n<Button class={className} {...rest} />\n";
    let page = "<script>\n\timport { Save } from \"$components/save\";\n\timport Plain from \"./Plain.svelte\";\n</script>\n\n<Save class=\"mt-2 p-3\">a</Save>\n<Plain class=\"p-3\" />\n";
    let files = [
        PACKAGE,
        STYLES,
        DESIGN,
        BUTTON,
        (
            "src/components/save/index.ts",
            "export { default as Save } from \"./Save.svelte\";\n",
        ),
        ("src/components/save/Save.svelte", wrapper),
        (
            "src/Plain.svelte",
            "<script>\n\tlet { class: className } = $props();\n</script>\n\n<p class={className}>a</p>\n",
        ),
        ("src/Page.svelte", page),
    ];
    assert_eq!(check(&files, "."), ["restyled-component p-3"]);
}

#[test]
fn components_that_hand_classes_to_each_other_are_followed_once() {
    let part = |other: &str| {
        format!(
            "<script>\n\timport Other from \"./{other}.svelte\";\n\tlet props = $props();\n</script>\n\n<Other {{...props}} class=\"p-2 {{props.class}}\" />\n"
        )
    };
    let files = [
        PACKAGE,
        STYLES,
        DESIGN,
        BUTTON,
        ("src/A.svelte", &*part("B")),
        ("src/B.svelte", &*part("A")),
    ];
    assert!(check(&files, ".").is_empty());
}
