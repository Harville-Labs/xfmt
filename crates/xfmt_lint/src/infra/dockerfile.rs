use crate::{Finding, Rule};

use super::{Pins, lines::lines};

const KEPT: &str = "Anyone who can pull the image can read this value. For a build, use `RUN --mount=type=secret`. For a running container, set it when the container starts.";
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
            if !is_stage(&stages, image) {
                let at = memchr::memmem::rfind(line, image).unwrap_or_default();
                pins.check_image(image, start + at, findings);
            }
            stages.extend(words.nth(1));
        } else if pins.by_hash && instruction.eq_ignore_ascii_case(b"COPY") {
            let image = words.find_map(|word| word.strip_prefix(b"--from="));
            let is_number = |image: &[u8]| image.iter().all(u8::is_ascii_digit);
            if let Some(image) =
                image.filter(|image| !is_number(image) && !is_stage(&stages, image))
            {
                let at = memchr::memmem::find(line, image).unwrap_or_default();
                pins.check_image(image, start + at, findings);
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
