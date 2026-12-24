//! What a `Cargo.toml` says about who can use a crate.

use std::fs;

use toml::Table;

use crate::tree::{Tree, ancestors};

/// Whether others can install the crate that a file belongs to. Without a `Cargo.toml` that rules it
/// out, they can.
pub(crate) fn is_library(tree: &Tree, file: &str) -> bool {
    let mut folders = ancestors(file).filter(|folder| {
        let entries = tree.entries(folder);
        entries.iter().any(|name| name == "Cargo.toml")
    });
    let Some(crate_folder) = folders.next() else {
        return true;
    };
    let Some(settings) = read(crate_folder) else {
        return true;
    };
    let publish = settings
        .get("package")
        .and_then(|package| package.get("publish"));
    let is_inherited = publish.is_some_and(|publish| {
        let workspace = publish.get("workspace");
        workspace.and_then(toml::Value::as_bool) == Some(true)
    });
    if !is_inherited {
        return !rules_out(publish);
    }
    let mut roots = std::iter::once(settings).chain(folders.filter_map(read));
    let root = roots.find_map(|mut settings| settings.remove("workspace"));
    let package = root.as_ref().and_then(|root| root.get("package"));
    !rules_out(package.and_then(|package| package.get("publish")))
}

fn read(folder: &str) -> Option<Table> {
    fs::read_to_string(format!("{folder}/Cargo.toml"))
        .ok()?
        .parse()
        .ok()
}

fn rules_out(publish: Option<&toml::Value>) -> bool {
    publish.is_some_and(|publish| {
        publish.as_bool() == Some(false) || publish.as_array().is_some_and(Vec::is_empty)
    })
}
