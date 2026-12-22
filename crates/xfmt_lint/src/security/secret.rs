use std::{ops::Range, path::Path};

use aho_corasick::packed::Searcher;
use memchr::{memmem, memrchr};

use crate::{Finding, Rule, place::Place};

#[derive(Debug, Clone, Copy)]
enum Format {
    Aws,
    GitHub,
    GitHubFineGrained,
    Anthropic,
    OpenAi,
    Slack,
    SlackWebhook,
    Stripe,
    PrivateKey,
}

const MARKERS: &[(&str, Format)] = &[
    ("AKIA", Format::Aws),
    ("ASIA", Format::Aws),
    ("ghp_", Format::GitHub),
    ("gho_", Format::GitHub),
    ("ghu_", Format::GitHub),
    ("ghs_", Format::GitHub),
    ("ghr_", Format::GitHub),
    ("github_pat_", Format::GitHubFineGrained),
    ("sk-ant-", Format::Anthropic),
    ("T3BlbkFJ", Format::OpenAi),
    ("xoxb-", Format::Slack),
    ("xoxp-", Format::Slack),
    ("xoxa-", Format::Slack),
    ("xoxr-", Format::Slack),
    ("xoxs-", Format::Slack),
    ("hooks.slack.com/services/T", Format::SlackWebhook),
    ("sk_live_", Format::Stripe),
    ("rk_live_", Format::Stripe),
    ("PRIVATE KEY-----", Format::PrivateKey),
];
const LONGEST_KEY: usize = 400;
const SHORTEST_KEY_BLOCK: usize = 60;

/// Finds keys whose format has a fixed prefix and length.
#[derive(Default)]
pub(crate) struct Secrets {
    searcher: Option<Searcher>,
}

impl Secrets {
    pub(crate) fn check(&mut self, path: &Path, source: &[u8], findings: &mut Vec<Finding>) {
        if self.searcher.is_none() {
            self.searcher = Searcher::new(MARKERS.iter().map(|(marker, _)| marker));
        }
        let Some(searcher) = &self.searcher else {
            return;
        };
        for found in searcher.find_iter(source) {
            let (_, format) = MARKERS[found.pattern().as_usize()];
            let Some((offset, name)) = format.read(source, found.start()..found.end()) else {
                continue;
            };
            if matches!(format, Format::PrivateKey) && is_sample(path, &source[..offset]) {
                continue;
            }
            let message = format!(
                "This is {name}. Anyone who can read this file can use it, so revoke it. Then read the new one from the environment or a secret store."
            );
            findings.push(Finding {
                rule: Rule::Secret,
                offset,
                message,
            });
        }
    }
}

/// Whether a private key is one made up for tests or documentation. Those use no other real keys.
fn is_sample(path: &Path, before: &[u8]) -> bool {
    let line = memrchr(b'\n', before).map_or(0, |newline| newline + 1);
    let line = before[line..].trim_ascii_start();
    let is_documentation = [&b"///"[..], b"//!", b"*"]
        .iter()
        .any(|start| line.starts_with(start));
    is_documentation
        || Place::of(path).holds_test_code
        || memmem::find(before, b"#[cfg(test)]").is_some()
}

impl Format {
    fn read(self, source: &[u8], marker: Range<usize>) -> Option<(usize, &'static str)> {
        if matches!(self, Self::PrivateKey) {
            return private_key(source, marker);
        }
        let is_dashed = matches!(
            self,
            Self::Anthropic | Self::OpenAi | Self::Slack | Self::SlackWebhook
        );
        let is_part = |byte: &u8| {
            byte.is_ascii_alphanumeric() || *byte == b'_' || (is_dashed && *byte == b'-')
        };
        let before = source[..marker.start]
            .iter()
            .rev()
            .take(LONGEST_KEY)
            .take_while(|byte| is_part(byte))
            .count();
        let is_slash = |byte: &u8| matches!(self, Self::SlackWebhook) && *byte == b'/';
        let after = source[marker.end..]
            .iter()
            .take(LONGEST_KEY)
            .take_while(|byte| is_part(byte) || is_slash(byte))
            .count();
        let start = match self {
            Self::OpenAi => marker.start - before,
            Self::SlackWebhook => marker.start,
            _ if before > 0 => return None,
            _ => marker.start,
        };
        let key = &source[start..marker.end + after];
        let rest = &source[marker.end..marker.end + after];
        let is_plain = |part: &[u8]| part.iter().all(u8::is_ascii_alphanumeric);
        let (is_key, name) = match self {
            Self::Aws => (
                rest.len() == 16
                    && rest
                        .iter()
                        .all(|byte| byte.is_ascii_uppercase() || (b'2'..=b'7').contains(byte)),
                "an AWS access key",
            ),
            Self::GitHub => (rest.len() == 36 && is_plain(rest), "a GitHub token"),
            Self::GitHubFineGrained => (rest.len() == 82 && rest[22] == b'_', "a GitHub token"),
            Self::Anthropic => (rest.len() >= 90, "an Anthropic API key"),
            Self::OpenAi => (
                key.starts_with(b"sk-") && key.len() >= 48,
                "an OpenAI API key",
            ),
            Self::Slack => (
                rest.len() >= 40
                    && rest.split(|&byte| byte == b'-').count() >= 3
                    && rest.iter().take(10).all(u8::is_ascii_digit),
                "a Slack token",
            ),
            Self::SlackWebhook => {
                let mut parts = rest.split(|&byte| byte == b'/');
                let is_workspace = parts.next().is_some_and(|part| part.len() >= 8);
                let is_channel = parts.next().is_some_and(|part| part.len() >= 9);
                let is_token = parts.next().is_some_and(|part| part.len() == 24);
                (
                    is_workspace && is_channel && is_token,
                    "a Slack webhook address",
                )
            }
            Self::Stripe => (rest.len() >= 24 && is_plain(rest), "a live Stripe key"),
            Self::PrivateKey => return None,
        };
        (is_key && !is_example(rest)).then_some((start, name))
    }
}

fn private_key(source: &[u8], marker: Range<usize>) -> Option<(usize, &'static str)> {
    let line = &source[marker.start.saturating_sub(24)..marker.start];
    let begin = memmem::rfind(line, b"-----BEGIN ")?;
    let start = marker.start - (line.len() - begin);
    let mut length = 0;
    let mut at = marker.end;
    while let Some(&byte) = source.get(at) {
        match byte {
            b'\\' if matches!(source.get(at + 1), Some(b'n' | b'r')) => at += 1,
            b'\\' | b'"' | b'\'' | b',' | b'+' if length % 64 == 0 => {}
            _ if byte.is_ascii_alphanumeric() || b"+/=".contains(&byte) => length += 1,
            _ if byte.is_ascii_whitespace() => {}
            _ => break,
        }
        if length == SHORTEST_KEY_BLOCK {
            let body = &source[marker.end..at];
            return (!is_example(body)).then_some((start, "a private key"));
        }
        at += 1;
    }
    None
}

/// Whether a key is a stand-in from documentation, such as one that ends in `EXAMPLE`.
fn is_example(key: &[u8]) -> bool {
    let key = key.to_ascii_lowercase();
    let has_run = |step: u8| {
        key.windows(6).any(|run| {
            run.windows(2)
                .all(|two| two[0].wrapping_add(step) == two[1])
        })
    };
    ["example", "test", "fake", "dummy", "your"]
        .iter()
        .any(|word| memmem::find(&key, word.as_bytes()).is_some())
        || has_run(0)
        || has_run(1)
}
