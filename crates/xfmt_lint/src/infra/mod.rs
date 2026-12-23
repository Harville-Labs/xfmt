//! Finds unsafe settings in the files that build and deploy a project.

mod dockerfile;
mod hash;
mod image;
mod lines;
mod script;
mod sql;
mod terraform;
mod workflow;

pub(crate) use script::comments as script_comments;
pub(crate) use workflow::is_workflow;

use std::path::Path;

use xfmt_syntax::Syntax;

use crate::{Finding, Rule, token::Token};

/// How an action or an image has to say which one it is.
#[derive(Clone, Copy)]
pub(crate) struct Pins {
    pub(crate) by_hash: bool,
}

impl Pins {
    fn check_image(self, image: &[u8], offset: usize, findings: &mut Vec<Finding>) {
        let message = if self.by_hash && hash::lacks_digest(image) {
            hash::IMAGE
        } else if !self.by_hash && image::is_moving(image) {
            image::MOVING
        } else {
            return;
        };
        findings.push(Finding::new(Rule::UnpinnedVersion, offset, message));
    }
}

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &[Token],
    pins: Pins,
    findings: &mut Vec<Finding>,
) {
    match syntax.name {
        "YAML" if workflow::is_workflow(path) => workflow::check(source, pins, findings),
        "YAML" => image::check_manifest(path, source, findings),
        "Dockerfile" => dockerfile::check(source, pins, findings),
        "SQL" => sql::check(path, source, tokens, findings),
        "Terraform" => terraform::check(source, tokens, findings),
        _ => {}
    }
}
