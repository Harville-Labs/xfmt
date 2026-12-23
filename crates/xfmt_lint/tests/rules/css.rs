use crate::support::{assert_fires, assert_rule, assert_silent};

const CSS: &str = "a.css";

#[test]
fn a_property_is_set_once_in_its_rule() {
    let fine = "a {\n  color: #fff;\n  b {\n    color: #fff;\n  }\n}\n";
    assert_rule(
        CSS,
        "duplicate-key",
        4,
        "a {\n  color: red;\n  top: 0;\n  color: blue;\n}\n",
        fine,
    );
    assert_fires(
        CSS,
        "duplicate-key",
        &[
            "a { top: 0; top: 1px; }",
            "a { --b: 1; --b: 2; }",
            "a { display: flex; display: flex; }",
            "a { float: left !important; float: left; }",
        ],
    );
}

#[test]
fn a_fallback_for_older_browsers_is_no_duplicate() {
    assert_silent(
        CSS,
        "duplicate-key",
        &[
            "a { height: 100vh; height: 100dvh; }",
            "a { color: #fff; color: lab(100% 0 0); }",
            "a { display: -webkit-box; top: 0; display: flex; }",
            "a { width: -moz-fit-content; width: fit-content; }",
            "@font-face { src: url(a.eot); src: url(a.woff2); }",
            "@utility a-* { --b: --value(integer); --b: --value([length]); }",
        ],
    );
}

#[test]
fn a_shorthand_overrides_what_is_above_it() {
    assert_rule(
        CSS,
        "overridden-property",
        2,
        "a {\n  padding-left: 0;\n  padding: 1px;\n}\n",
        "a {\n  padding: 1px;\n  padding-left: 0;\n}\n",
    );
    assert_silent(
        CSS,
        "overridden-property",
        &[
            "a { padding-left: 0 !important; padding: 1px; }",
            "a { border-radius: 1px; border: 0; }",
            "a { border-collapse: collapse; border: 0; }",
            "a { animation-timeline: --b; animation: c 1s; }",
            "a { b { margin-top: 0; } margin: 0; }",
        ],
    );
}

#[test]
fn a_property_exists() {
    assert_rule(
        CSS,
        "unknown-property",
        2,
        "a {\n  text-size: 1em;\n}\n",
        "a {\n  font-size: 1em;\n}\n",
    );
    assert_silent(
        CSS,
        "unknown-property",
        &[
            "a { --text-size: 1em; -webkit-text-size: 1em; *zoom: 1; COLOR: red; }",
            "@font-face { src: url(a.woff2); ascent-override: 90%; }",
            "@property --b { syntax: '*'; inherits: false; }",
            "a { @media print { color: red; } &:hover { color: red; } }",
        ],
    );
}

#[test]
fn a_rule_has_something_in_it() {
    assert_rule(
        CSS,
        "empty-block",
        1,
        "a {\n}\n",
        "@layer base {}\n@font-face {}\na { b { top: 0; } }\n",
    );
    assert_fires(CSS, "empty-block", &["@media print {}"]);
    assert_silent(CSS, "empty-block", &["a { /* b */ }"]);
}

#[test]
fn a_color_and_a_unit_exist() {
    let fine = "a {\n  color: #abcd;\n  width: calc(1PX + 2cqi);\n  fill: url(#abcde);\n}\n";
    assert_rule(CSS, "invalid-value", 2, "a {\n  color: #abcde;\n}\n", fine);
    assert_fires(
        CSS,
        "invalid-value",
        &["a { width: 10xp; }", "a { color: #ggg; }"],
    );
    assert_silent(
        CSS,
        "invalid-value",
        &[
            "a { --b: #abcde 10xp; }",
            "@font-face { unicode-range: U+0025-00FF, u+4??; }",
            "a { background: url(data:image/png,#abcde10xp); }",
            "a { image-set: 2x; transition: 1e3ms; grid-area: a10xp; }",
        ],
    );
}
