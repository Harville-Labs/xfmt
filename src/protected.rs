use std::path::Path;

use memchr::{memchr, memmem, memrchr};
use xfmt_syntax::Syntax;

const ENCRYPTED_VALUE: &[u8] = b"ENC[AES256_GCM";

/// Whether a file belongs to a tool that has to be the only one to write it.
pub(crate) fn is_lockfile(path: &Path, syntax: &Syntax) -> bool {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    is_configuration(syntax)
        && (stem == "pylock"
            || stem.starts_with("pylock.")
            || stem.ends_with("-lock")
            || stem.ends_with(".lock"))
}

/// Whether SOPS wrote the file. Its signature covers every value, encrypted or not.
pub(crate) fn is_encrypted(source: &[u8], syntax: &Syntax) -> bool {
    is_configuration(syntax)
        && (memmem::find(source, ENCRYPTED_VALUE).is_some()
            || match syntax.name {
                "TOML" => has_sops_table(source),
                _ => has_sops_key(source),
            })
}

fn is_configuration(syntax: &Syntax) -> bool {
    matches!(syntax.name, "YAML" | "TOML")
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
