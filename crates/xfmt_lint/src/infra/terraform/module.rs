use memchr::memmem;

use crate::{Finding, Rule, hcl::Document};

const NO_VERSION: &str = "This takes the newest version of the module each time, so a plan that works today can break tomorrow. Add `version = \"~> 1.2\"` with the version that you use.";
const NO_REFERENCE: &str = "This takes whatever the module's main branch holds, so a plan that works today can change tomorrow. End the source with `?ref=` and a tag or a commit.";
const BRANCHES: &[&[u8]] = &[b"HEAD", b"develop", b"main", b"master"];

/// Checks which version of each module a file asks for.
pub(super) fn check(document: &Document, findings: &mut Vec<Finding>) {
    let modules = document
        .blocks()
        .filter(|(_, block)| block.parent.is_none() && document.name(block) == b"module");
    for (index, _) in modules {
        let Some(item) = document.attribute(index, b"source") else {
            continue;
        };
        let source = document.string(item).unwrap_or_default();
        let message = if is_in_registry(source) {
            let has_version = document.attribute(index, b"version").is_some();
            (!has_version).then_some(NO_VERSION)
        } else {
            (is_repository(source) && is_moving(source)).then_some(NO_REFERENCE)
        };
        if let Some(message) = message {
            let at = document.start(item.open);
            findings.push(Finding::new(Rule::UnpinnedVersion, at, message));
        }
    }
}

/// Whether a source is a name such as `terraform-aws-modules/vpc/aws`, with or without a host.
fn is_in_registry(source: &[u8]) -> bool {
    let address = memmem::find(source, b"//").map_or(source, |at| &source[..at]);
    let parts: Vec<&[u8]> = address.split(|&byte| byte == b'/').collect();
    let is_plain = |part: &&[u8]| {
        let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        !part.is_empty() && part.iter().all(is_part)
    };
    match parts[..] {
        [_, _, _] => parts.iter().all(is_plain),
        [host, ..] if parts.len() == 4 => {
            memchr::memchr(b'.', host).is_some_and(|dot| dot > 0)
                && !is_code_host(host)
                && parts[1..].iter().all(is_plain)
        }
        _ => false,
    }
}

fn is_code_host(host: &[u8]) -> bool {
    matches!(host, b"github.com" | b"bitbucket.org")
}

fn is_repository(source: &[u8]) -> bool {
    let host = source.split(|&byte| byte == b'/').next();
    source.starts_with(b"git::") || source.starts_with(b"git@") || host.is_some_and(is_code_host)
}

/// Whether no tag or commit follows the address of a repository.
fn is_moving(source: &[u8]) -> bool {
    let Some(at) = memmem::find(source, b"ref=") else {
        return true;
    };
    let reference = source[at + 4..].split(|&byte| byte == b'&').next();
    BRANCHES.contains(&reference.unwrap_or_default())
}
