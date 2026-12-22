use crate::support::{assert_fires, assert_only, assert_silent, findings};

const FILE: &str = "predictable-file";
const RANDOM: &str = "weak-random";
const SECRET: &str = "secret";

#[test]
fn a_temporary_file_has_no_guessable_name() {
    assert_only(
        "a.py",
        FILE,
        1,
        "path = tempfile.mktemp()\n",
        "path = tempfile.mkdtemp()\n",
    );
    assert_silent(
        "a.py",
        FILE,
        &[
            "path = factory.mktemp(\"a\")\n",
            "path = tempfile.mktemp(dir=private)\n",
        ],
    );
    assert_fires("a.c", FILE, &["void f(void) { char *p = tmpnam(0); }\n"]);
    assert_silent("a.h", FILE, &["char *tmpnam(char *);\n"]);
}

#[test]
fn a_secret_is_not_predictable() {
    assert_only(
        "a.py",
        RANDOM,
        1,
        "password = \"\".join(random.choices(letters, k=12))\n",
        "password = \"\".join(secrets.choice(letters) for _ in range(12))\n",
    );
    assert_fires(
        "a.ts",
        RANDOM,
        &[
            "const resetToken = Math.random().toString(36);\n",
            "const user = { apiKey: Math.random().toString(36) };\n",
        ],
    );
    assert_silent(
        "a.py",
        RANDOM,
        &[
            "token = random.choice(tokens)\n",
            "salty = random.random()\n",
        ],
    );
    assert_silent("a.ts", RANDOM, &["const x = Math.random();\n"]);
}

#[test]
fn a_key_in_the_source_is_reported_without_its_text() {
    let letters = "aB3dE6gH9jK2mN5pQ8sT1vW4yZ7cF0hJ3lM6oR9u";
    let digits = "7291840365";
    let keys = [
        format!("{}{}", "AK", "IAZ7QPL2MXW4RTN6YB"),
        ["gh", "p_", &letters[..36]].concat(),
        format!("{}{letters}{letters}{letters}", "sk-ant-api03-"),
        format!(
            "{}{}T3Blbk{}{}",
            "sk-proj-",
            &letters[..30],
            "FJ",
            &letters[..30]
        ),
        format!("{}{digits}-{digits}-{}", "xoxb-", &letters[..24]),
        ["sk_li", "ve_", &letters[..30]].concat(),
    ];
    for key in &keys {
        for path in [
            "a.py",
            "a.ts",
            "a.rs",
            "a.go",
            "a.yaml",
            "a.toml",
            "tests/test_a.py",
        ] {
            let source = match path.rsplit('.').next().unwrap() {
                "yaml" => format!("key: {key}\n"),
                "go" => format!("package a\n\nvar key = \"{key}\"\n"),
                "ts" | "rs" => format!("const key = \"{key}\";\n"),
                _ => format!("key = \"{key}\"\n"),
            };
            let found = findings(path, &source);
            let secret = found.iter().find(|finding| finding.rule.name() == SECRET);
            let secret = secret.unwrap_or_else(|| panic!("should fire in {path}"));
            assert_eq!(&source[secret.offset..][..4], &key[..4]);
            assert!(!secret.message.contains(key.as_str()));
        }
        let longer = format!("key = \"x{key}\"\n");
        assert_silent("a.py", SECRET, &[&longer]);
    }
    let example = format!("key = \"{}{}\"\n", "AK", "IAIOSFODNN7EXAMPLE");
    assert_silent("a.py", SECRET, &[&example]);
}

#[test]
fn a_private_key_is_reported_when_its_body_is_there() {
    let body = "MIIEowIBAAKCAQEAt3v9Qm2x7RkLp4sW8yZc1Nf6Hj0BgTqXeUoVi5DaMwKrPb";
    let edge = |word: &str| format!("-----{word} RSA PRIVATE KEY-----");
    let whole = format!(
        "key = \"\"\"{}\n{body}\n{}\"\"\"\n",
        edge("BEGIN"),
        edge("END")
    );
    assert_fires("a.py", SECRET, &[&whole]);
    let escaped = format!("key = \"{}\\n{body}\\n\"\n", edge("BEGIN"));
    assert_fires("a.py", SECRET, &[&escaped]);
    assert_silent("tests/test_a.py", SECRET, &[&whole]);
    let documented = format!(
        "/// const KEY: &str = \"{}\n/// {body}\nfn f() {{}}\n",
        edge("BEGIN")
    );
    assert_silent("a.rs", SECRET, &[&documented]);
    let header = format!("is_key = text.startswith(\"{}\")\n", edge("BEGIN"));
    assert_silent("a.py", SECRET, &[&header]);
}
