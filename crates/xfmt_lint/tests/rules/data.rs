use crate::support::{assert_rule, lint};

const DUPLICATE: &str = "duplicate-key";

#[test]
fn a_yaml_key_is_set_once_in_its_mapping() {
    let fine = "a: 1\nb:\n  a: 1\nc:\n  - a: 1\n  - a: 1\n---\na: 1\n";
    assert_rule("a.yaml", DUPLICATE, 4, "a: 1\nb:\n  a: 1\na: 2\n", fine);
    assert_rule(
        "a.yaml",
        DUPLICATE,
        3,
        "- a: 1\n  b: 2\n  a: 3\n",
        "- a: 1\n- a: 1\n",
    );
    assert_rule(
        "a.yaml",
        DUPLICATE,
        2,
        "a: 1\n\"a\": 2\n",
        "1: a\n\"1\": b\n",
    );
    assert_rule(
        "a.yaml",
        DUPLICATE,
        2,
        "a: 1\r\na: 2\r\n",
        "a: 1\r\nb: 2\r\n",
    );
    let merged = "a: &a {}\nb: &b {}\nc:\n  <<: *a\n  <<: *b\n";
    assert_eq!(lint("a.yaml", merged), []);
}

#[test]
fn a_yaml_key_in_brackets_is_set_once_in_its_mapping() {
    let fine =
        "a: {b: 1, c: {b: 1}, d: [{b: 1}, {b: 1}], e: b}\nf: {u: http://b:1, b: 'b: 1, b: 2'}\n";
    assert_rule("a.yaml", DUPLICATE, 1, "a: {b: {b: 1}, 'b': 2}\n", fine);
}

#[test]
fn an_alias_needs_an_anchor_above_it() {
    let rule = "undefined-alias";
    let fine = "a: &x 1\nb: *x\nc: &y\n  - *x\nd: [&z 1, *z, *y]\ne: '*no'\nf: a *b*\n";
    assert_rule("a.yaml", rule, 1, "a: *x\nb: &x 1\n", fine);
    assert_rule(
        "a.yaml",
        rule,
        3,
        "a: &x 1\n---\nb: [*x]\n",
        "&k a: 1\nb: *k\n",
    );
}

#[test]
fn a_boolean_is_true_or_false() {
    let rule = "ambiguous-boolean";
    let fine = "on: push\na: true\nb: False\nc: 'yes'\nd: !!str no\ne: [\"on\"]\nf: yes please\n";
    assert_rule("a.yaml", rule, 2, "a: 1\nb: yes\n", fine);
    assert_rule("a.yaml", rule, 1, "a: [NO, 1]\n", "a: {no: 1}\n");
}

#[test]
fn a_yaml_template_is_not_checked() {
    assert_eq!(lint("a.yaml", "a: yes\n{{ if .x }}\na: 1\n{{ end }}\n"), []);
}

#[test]
fn a_toml_key_is_set_once_in_its_table() {
    let fine = "a = 1\n[b]\na = 1\nc.d = 1\nc.e = 2\n[[f]]\na = { a = 1, b.c = 1, b.d = 2 }\n[[f]]\na = [{ a = 1 }, { a = 1 }]\n";
    assert_rule("a.toml", DUPLICATE, 2, "a = 1\n\"a\" = 2\n", fine);
    assert_rule(
        "a.toml",
        DUPLICATE,
        2,
        "a = 1\r\na = 2\r\n",
        "a = 1\r\nb = 2\r\n",
    );
    assert_rule(
        "a.toml",
        DUPLICATE,
        1,
        "a = { b = 1, b = 2 }\n",
        "a = { b = 1, c = 2 }\n",
    );
    assert_rule(
        "a.toml",
        DUPLICATE,
        2,
        "a = { b = 1 }\na.c = 2\n",
        "a.b = 1\na.c = 2\n",
    );
}

#[test]
fn a_toml_table_is_defined_once() {
    let fine = "[a.b]\n[a]\n[a.c]\n[[d]]\n[d.e]\n[[d]]\n[d.e]\n";
    assert_rule("a.toml", DUPLICATE, 3, "[a]\n[b]\n[a]\n", fine);
    assert_rule("a.toml", DUPLICATE, 2, "a = 1\n[a.b]\n", "a.b = 1\n[a.c]\n");
    assert_rule("a.toml", DUPLICATE, 2, "[a]\n[[a]]\n", "[[a]]\n[[a]]\n");
    assert_rule(
        "a.toml",
        DUPLICATE,
        4,
        "[a.b]\nc = 1\n[a]\nb.d = 2\n",
        "[a.b]\n[a]\nc.d = 2\n",
    );
}

#[test]
fn a_json_key_is_set_once_in_its_object() {
    let fine = "{ \"a\": [{ \"a\": 1 }, { \"a\": 1 }], \"b\": { \"a\": \"b\" }, \"c\": \"a\" }\n";
    assert_rule("a.json", DUPLICATE, 3, "{\n\"a\": 1,\n\"a\": 2\n}\n", fine);
    assert_rule(
        "a.json",
        DUPLICATE,
        3,
        "{\r\n\"a\": [1, 2],\r\n\"a\": 2\r\n}\r\n",
        "{\r\n\"a\": 1\r\n}\r\n",
    );
    let notes = "{ \"//\": \"one\", \"//\": \"two\" }\n";
    assert_rule("a.json5", DUPLICATE, 1, "{ a: 1, 'a': 2 }", notes);
    let many: String = (0..50).map(|key| format!("\"{key}\": 1, ")).collect();
    assert_rule(
        "a.json",
        DUPLICATE,
        1,
        &format!("{{ {many}\"7\": 1 }}"),
        &format!("{{ {many}\"x\": 1 }}"),
    );
}

#[test]
fn a_merge_conflict_in_json_is_reported() {
    let broken = "{\n<<<<<<< HEAD\n\"a\": 1\n=======\n\"a\": 2\n>>>>>>> b\n}\n";
    let fine = "{\n\"a\": \"<<<<<<< HEAD\"\n}\n";
    assert_rule("a.json", "merge-conflict", 2, broken, fine);
}
