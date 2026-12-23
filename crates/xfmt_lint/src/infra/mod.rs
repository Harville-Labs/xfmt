//! Finds unsafe settings in the files that build and deploy a project.

mod dockerfile;
mod image;
mod lines;
mod terraform;
mod workflow;

use std::path::Path;

use xfmt_syntax::Syntax;

use crate::{Finding, place::Place, token::Token};

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &[Token],
    findings: &mut Vec<Finding>,
) {
    match syntax.name {
        "YAML" if workflow::is_workflow(path) => workflow::check(source, findings),
        "YAML" if !Place::of(path).holds_test_code => image::check_manifest(source, findings),
        "Dockerfile" => dockerfile::check(source, findings),
        "Terraform" => terraform::check(source, tokens, findings),
        _ => {}
    }
}
