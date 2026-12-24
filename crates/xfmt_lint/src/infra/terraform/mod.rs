//! Checks Terraform files.

mod module;
mod network;

use std::path::Path;

use crate::{Finding, Rule, hcl::Document, infra::credential, place::Place, token::Token};

const WRITTEN: &str = "Anyone who can read this file can use this value. Read it from a secret store, or from a variable with `sensitive = true` and no default.";

pub(super) fn check(path: &Path, source: &[u8], tokens: &[Token], findings: &mut Vec<Finding>) {
    network::check(source, tokens, findings);
    if Place::of(path).holds_test_code {
        return;
    }
    let Some(document) = Document::read(source) else {
        return;
    };
    module::check(&document, findings);
    check_secrets(&document, findings);
}

fn check_secrets(document: &Document, findings: &mut Vec<Finding>) {
    for (_, item) in document.attributes() {
        let block = document.parent(item);
        let kind = block.map_or(&b""[..], |block| document.name(block));
        let name = match (kind, document.name(item)) {
            (b"variable", b"default") => {
                let label = block.and_then(|block| document.labels(block).next());
                label.map_or(&b""[..], |(_, label)| label)
            }
            (b"variable" | b"output" | b"locals", _) => continue,
            (_, name) => name,
        };
        let value = document.string(item).unwrap_or_default();
        if credential::is_written(name, value) {
            let at = document.start(item.open);
            findings.push(Finding::new(Rule::Secret, at, WRITTEN));
        }
    }
}
