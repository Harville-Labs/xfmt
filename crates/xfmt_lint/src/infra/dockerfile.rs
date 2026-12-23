use crate::{Finding, Rule};

use super::{Pins, lines::lines};

const KEPT: &str = "Anyone who can pull the image can read this value. For a build, use `RUN --mount=type=secret`. For a running container, set it when the container starts.";
const HIDDEN: &str = "A variable decides which image this pulls, so no digest fixes it. Write the image out with its digest, or give the variable a default that has one.";
const SECRETS: &[&str] = &[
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
];

pub(super) fn check(source: &[u8], pins: Pins, findings: &mut Vec<Finding>) {
    let mut stages: Vec<&[u8]> = Vec::new();
    let mut continues = false;
    for (start, line) in lines(source) {
        let was_continued =
            std::mem::replace(&mut continues, line.trim_ascii_end().ends_with(b"\\"));
        if was_continued {
            continue;
        }
        let mut words = line
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty());
        let Some(instruction) = words.next() else {
            continue;
        };
        if instruction.eq_ignore_ascii_case(b"FROM") {
            let mut words = words.skip_while(|word| word.starts_with(b"--"));
            let image = words.next().unwrap_or_default();
            let at = start + memchr::memmem::rfind(line, image).unwrap_or_default();
            if pins.by_hash && hides_image(source, &stages, image) {
                findings.push(Finding::new(Rule::UnpinnedVersion, at, HIDDEN));
            } else if !is_stage(&stages, image) {
                pins.check_image(image, at, findings);
            }
            stages.extend(words.nth(1));
        } else if pins.by_hash && instruction.eq_ignore_ascii_case(b"COPY") {
            let image = words.find_map(|word| word.strip_prefix(b"--from="));
            let is_number = |image: &[u8]| image.iter().all(u8::is_ascii_digit);
            if let Some(image) =
                image.filter(|image| !is_number(image) && !is_stage(&stages, image))
            {
                let at = start + memchr::memmem::find(line, image).unwrap_or_default();
                if hides_image(source, &stages, image) {
                    findings.push(Finding::new(Rule::UnpinnedVersion, at, HIDDEN));
                } else {
                    pins.check_image(image, at, findings);
                }
            }
        } else if instruction.eq_ignore_ascii_case(b"ENV")
            || instruction.eq_ignore_ascii_case(b"ARG")
        {
            let is_argument = instruction.eq_ignore_ascii_case(b"ARG");
            let mut words = words.peekable();
            while let Some(word) = words.next() {
                let mut parts = word.splitn(2, |&byte| byte == b'=');
                let name = parts.next().unwrap_or_default();
                let value = match parts.next() {
                    Some(value) => Some(value),
                    None if is_argument => None,
                    None => words.next(),
                };
                if is_secret(name) && value.map_or(is_argument, is_real) {
                    let at = memchr::memmem::find(line, word).unwrap_or_default();
                    findings.push(Finding::new(Rule::Secret, start + at, KEPT));
                }
            }
        }
    }
}

fn is_stage(stages: &[&[u8]], image: &[u8]) -> bool {
    stages.iter().any(|stage| stage.eq_ignore_ascii_case(image))
}

/// Whether a variable in the name of an image can lead to any build of it. It can also choose
/// between the stages above, as in `FROM tool-${TARGETARCH}`, or have a default with a digest.
fn hides_image(source: &[u8], stages: &[&[u8]], image: &[u8]) -> bool {
    let Some(at) = memchr::memchr(b'$', image) else {
        return false;
    };
    let (before, variable) = image.split_at(at);
    let name = variable[1..].strip_prefix(b"{").unwrap_or(&variable[1..]);
    let length = name
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
        .count();
    let name = &name[..length];
    let is_choice = !before.is_empty()
        && stages
            .iter()
            .any(|stage| stage.len() > at && stage[..at].eq_ignore_ascii_case(before));
    let has_digest = |text: &[u8]| memchr::memmem::find(text, b"@sha256:").is_some();
    let sets_digest = |line: &[u8]| {
        let mut words = line.split(u8::is_ascii_whitespace);
        words
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case(b"ARG"))
            && words.any(|word| {
                word.strip_prefix(name)
                    .is_some_and(|value| value.starts_with(b"=") && has_digest(value))
            })
    };
    !is_choice && !has_digest(image) && !lines(source).any(|(_, line)| sets_digest(line))
}

fn is_secret(name: &[u8]) -> bool {
    let name = String::from_utf8_lossy(name).to_ascii_uppercase();
    SECRETS.iter().any(|secret| {
        name.strip_suffix(secret)
            .is_some_and(|before| before.is_empty() || before.ends_with('_'))
    })
}

/// Whether a value is more than a stand-in that lets the build run.
fn is_real(value: &[u8]) -> bool {
    let value = String::from_utf8_lossy(value).to_ascii_lowercase();
    let value = value.trim_matches(['"', '\'']);
    let is_sample = SAMPLES.iter().any(|sample| value.contains(sample));
    let is_varied = value.bytes().any(|byte| Some(byte) != value.bytes().next());
    is_varied && !is_sample && value.len() >= 6
}
