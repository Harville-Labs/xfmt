use std::{ffi::OsStr, path::Path};

use memchr::{memchr, memchr_iter, memchr2_iter, memmem, memrchr};
use xfmt_syntax::Syntax;

const ENCRYPTED_VALUE: &[u8] = b"ENC[AES256_GCM";
/// JSON files that npm, Xcode or Cargo writes, in its own layout or with a checksum.
const OWNED_NAMES: &[&str] = &[
    "npm-shrinkwrap.json",
    "Contents.json",
    ".cargo-checksum.json",
    ".cargo_vcs_info.json",
];
/// The file in which Terraform keeps the checksums of its providers.
const TERRAFORM_LOCK: &str = ".terraform.lock";
/// Files that hold either JSON or YAML.
const JSON_OR_YAML: &[&str] = &[".eslintrc", ".prettierrc", ".stylelintrc"];
const MAX_JSON_SIZE: u64 = 1_000_000;
/// The bytes in an average line of a minified style sheet, and the `{` and `;` in it.
const LONG_LINE: usize = 200;
const ENDS_PER_LINE: usize = 4;

/// Whether a file belongs to a tool that has to be the only one to write it.
pub(crate) fn is_lockfile(path: &Path, syntax: &Syntax) -> bool {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    if syntax.name == "HCL" {
        return stem == TERRAFORM_LOCK;
    }
    let is_owned = |name| OWNED_NAMES.contains(&name);
    is_configuration(syntax)
        && (path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(is_owned)
            || stem == "pylock"
            || stem.starts_with("pylock.")
            || stem.ends_with("-lock")
            || stem.ends_with(".lock"))
}

/// Whether a file is JSON that holds data, which nobody reads or wants to see rewritten.
pub(crate) fn is_data(size: u64, syntax: &Syntax) -> bool {
    syntax.name == "JSON" && size > MAX_JSON_SIZE
}

/// Whether a program squeezed a style sheet onto a few long lines. A long `url(data:...)` alone
/// doesn't count, since a person can have pasted it.
pub(crate) fn is_minified(path: &Path, source: &[u8], syntax: &Syntax) -> bool {
    if syntax.name != "CSS" {
        return false;
    }
    let name = path.file_name().and_then(OsStr::to_str);
    let lines = memchr_iter(b'\n', source).count() + 1;
    let ends = memchr2_iter(b'{', b';', source).count();
    name.is_some_and(|name| name.contains(".min."))
        || (source.len() > LONG_LINE * lines && ends > ENDS_PER_LINE * lines)
}

/// Whether a file that can hold JSON or YAML holds YAML.
pub(crate) fn is_yaml(path: &Path, source: &[u8]) -> bool {
    let name = path.file_name().and_then(OsStr::to_str);
    name.is_some_and(|name| JSON_OR_YAML.contains(&name))
        && !source.trim_ascii_start().starts_with(b"{")
}

/// Whether SOPS wrote the file. Its signature covers every value, encrypted or not.
pub(crate) fn is_encrypted(source: &[u8], syntax: &Syntax) -> bool {
    is_configuration(syntax)
        && (memmem::find(source, ENCRYPTED_VALUE).is_some()
            || match syntax.name {
                "TOML" => has_sops_table(source),
                "JSON" => has_sops_member(source),
                _ => has_sops_key(source),
            })
}

fn is_configuration(syntax: &Syntax) -> bool {
    matches!(syntax.name, "YAML" | "TOML" | "JSON")
}

fn has_sops_member(source: &[u8]) -> bool {
    let name = b"\"sops\"";
    memmem::find_iter(source, name).any(|at| {
        let rest = source[at + name.len()..].trim_ascii_start();
        let value = rest.strip_prefix(b":").map(<[u8]>::trim_ascii_start);
        value.is_some_and(|value| value.starts_with(b"{"))
    })
}

fn has_sops_key(source: &[u8]) -> bool {
    let is_json = source.trim_ascii_start().starts_with(b"{");
    (is_json && memmem::find(source, b"\"sops\"").is_some())
        || lines_with_sops(source)
            .any(|(_, line)| key_after(line).is_some_and(|rest| rest.starts_with(b":")))
}

fn has_sops_table(source: &[u8]) -> bool {
    let first_table = if source.starts_with(b"[") {
        0
    } else {
        memmem::find(source, b"\n[").unwrap_or(source.len())
    };
    lines_with_sops(source).any(|(start, line)| {
        let name = line.trim_ascii_start();
        let name = name.strip_prefix(b"[").unwrap_or(name);
        let name = name.strip_prefix(b"[").unwrap_or(name);
        let is_header = name.len() < line.trim_ascii_start().len();
        let is_top_level = is_header || start <= first_table;
        let rest = key_after(name.trim_ascii_start());
        is_top_level && rest.is_some_and(|rest| matches!(rest.first(), Some(b']' | b'.' | b'=')))
    })
}

fn lines_with_sops(source: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    memmem::find_iter(source, b"sops").map(|at| {
        let start = memrchr(b'\n', &source[..at]).map_or(0, |newline| newline + 1);
        let end = memchr(b'\n', &source[at..]).map_or(source.len(), |end| at + end);
        (start, &source[start..end])
    })
}

/// Returns what follows a `sops` key that starts the line.
fn key_after(line: &[u8]) -> Option<&[u8]> {
    let quote = line.first().filter(|byte| matches!(byte, b'"' | b'\''));
    let name = &line[usize::from(quote.is_some())..];
    let rest = name.strip_prefix(b"sops")?;
    let rest = match quote {
        Some(quote) => rest.strip_prefix(std::slice::from_ref(quote))?,
        None => rest,
    };
    Some(rest.trim_ascii_start())
}
