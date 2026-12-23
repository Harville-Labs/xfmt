//! Finds unsafe settings in the files that build and deploy a project.

mod dockerfile;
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

use crate::{Finding, token::Token};

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &[Token],
    findings: &mut Vec<Finding>,
) {
    match syntax.name {
        "YAML" if workflow::is_workflow(path) => workflow::check(source, findings),
        "YAML" => image::check_manifest(path, source, findings),
        "Dockerfile" => dockerfile::check(source, findings),
        "SQL" => sql::check(path, source, tokens, findings),
        "Terraform" => terraform::check(source, tokens, findings),
        _ => {}
    }
}
