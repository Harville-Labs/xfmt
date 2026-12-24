//! Tells which settings hold a password or a key.

const NAMES: &[&str] = &[
    "PASSWORD",
    "PASSWD",
    "TOKEN",
    "SECRET",
    "API_KEY",
    "APIKEY",
    "ACCESS_KEY",
    "PRIVATE_KEY",
    "SECRET_KEY",
];
const SAMPLES: &[&str] = &[
    "dummy",
    "placeholder",
    "example",
    "test",
    "fake",
    "build",
    "change",
    "none",
    "unused",
    "default",
    "your",
    "insert",
];
const SHORTEST: usize = 6;

/// Whether a setting that is named like a secret, as `DB_PASSWORD` is, holds a real one.
pub(super) fn is_written(name: &[u8], value: &[u8]) -> bool {
    let is_password = name
        .to_ascii_uppercase()
        .windows(4)
        .any(|part| part == b"PASS");
    is_named(name) && is_real(value, is_password)
}

pub(super) fn is_named(name: &[u8]) -> bool {
    let name = String::from_utf8_lossy(name).to_ascii_uppercase();
    NAMES.iter().any(|secret| {
        name.strip_suffix(secret)
            .is_some_and(|before| before.is_empty() || before.ends_with('_'))
    })
}

/// Whether a value is more than a stand-in, a path, or the name of a secret that is kept
/// elsewhere, as in `fastly-api-key`.
fn is_real(value: &[u8], is_password: bool) -> bool {
    let value = String::from_utf8_lossy(value);
    let value = value.trim_matches(['"', '\'']);
    let lower = value.to_ascii_lowercase();
    let is_sample = SAMPLES.iter().any(|sample| lower.contains(sample));
    let is_varied = value.bytes().any(|byte| Some(byte) != value.bytes().next());
    let is_word = value.bytes().all(|byte| byte.is_ascii_lowercase());
    let is_part = |byte: u8| byte.is_ascii_lowercase() || matches!(byte, b'-' | b'_' | b'/');
    let is_name = value.bytes().all(is_part) && !(is_word && is_password);
    is_varied && !is_sample && !is_name && !value.starts_with(['/', '<']) && value.len() >= SHORTEST
}
