use xfmt_format::dockerfile::words;

use super::Line;
use crate::{Finding, Rule, infra::credential};

const KEPT: &str = "Anyone who can pull the image can read this value. For a build, use `RUN --mount=type=secret`. For a running container, set it when the container starts.";

pub(super) fn check(line: &Line, findings: &mut Vec<Finding>) {
    let is_argument = line.keyword() == b"ARG";
    let mut words = words(&line.text);
    while let Some(word) = words.next() {
        let mut parts = word.splitn(2, |&byte| byte == b'=');
        let name = parts.next().unwrap_or_default();
        let value = match parts.next() {
            Some(value) => Some(value),
            None if is_argument => None,
            None => words.next(),
        };
        let is_kept = match value {
            Some(value) => credential::is_written(name, value),
            None => is_argument && credential::is_named(name),
        };
        if is_kept {
            findings.push(line.report(Rule::Secret, word, KEPT));
        }
    }
}
