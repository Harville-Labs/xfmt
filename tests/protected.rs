#![allow(clippy::unwrap_used)]

use std::{fs, process::Command};

use tempfile::TempDir;

/// Runs xfmt on one file. Returns what it printed, and the file afterwards.
fn xfmt(name: &str, contents: &str) -> (String, String) {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join(name);
    fs::write(&path, contents).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .arg(directory.path())
        .output()
        .unwrap();
    assert!(output.stderr.is_empty());
    (
        String::from_utf8(output.stdout).unwrap(),
        fs::read_to_string(&path).unwrap(),
    )
}

#[track_caller]
fn is_left_alone(name: &str, contents: &str) {
    let (printed, after) = xfmt(name, contents);
    assert_eq!((printed.as_str(), after.as_str()), ("", contents), "{name}");
}

#[test]
fn files_encrypted_with_sops_are_neither_formatted_nor_linted() {
    let files = [
        (
            "a.yaml",
            "a:   ENC[AES256_GCM,data:x,type:str] # why\nb: 1\n",
        ),
        ("a.yml", "a:   1 # why\nsops:\n    mac: x\n"),
        ("b.yaml", "a:   1\n\"sops\" : {mac:   x}\n"),
        ("c.yaml", "{\"a\":   1, \"sops\": {\"mac\": \"x\"}}\n"),
        ("a.toml", "a   = 1 # why\n[sops]\nmac = 'x'\n"),
        ("b.toml", "a   = 1\n[sops.age]\nmac = 'x'\n"),
        ("c.toml", "a   = 1\n[[ sops.age ]]\nmac = 'x'\n"),
        ("d.toml", "sops   = {mac='x'}\n"),
        ("e.toml", "a   = 'ENC[AES256_GCM,data:x,type:str]'\n"),
    ];
    for (name, contents) in files {
        is_left_alone(name, contents);
    }
}

#[test]
fn a_setting_that_mentions_sops_does_not_protect_a_file() {
    let (_, after) = xfmt("mise.toml", "[tools]\nsops   = '3'\n");
    assert_eq!(after, "[tools]\nsops = '3'\n");
    let (_, after) = xfmt("a.toml", "a   = 'sops'\nsops_version   = 1\n");
    assert_eq!(after, "a = 'sops'\nsops_version = 1\n");
}

#[test]
fn lockfiles_are_neither_formatted_nor_linted() {
    let names = [
        "pnpm-lock.yaml",
        "conda-lock.yml",
        "linux.conda-lock.yml",
        "packages.lock.yaml",
    ];
    for name in names {
        is_left_alone(name, "a:   1 # why\n");
    }
    for name in ["pylock.toml", "pylock.dev.toml", "poetry-lock.toml"] {
        is_left_alone(name, "a   = 1 # why\n");
    }
}

#[test]
fn yaml_templates_are_linted_but_never_formatted() {
    let files = [
        "a:   {{ .Values.x }}\n",
        "{{- if .Values.x }}\na:   1\n{{- end }}\n",
        "{% if x %}\na:   1\n{% endif %}\n",
    ];
    for contents in files {
        is_left_alone("a.yaml", contents);
    }
    let contents = "a:   {{ x }}\n# TODO: b = 1\n";
    let (printed, after) = xfmt("a.yaml", contents);
    assert_eq!(after, contents);
    assert!(printed.contains("a.yaml:2:"), "{printed}");
}

#[test]
fn braces_inside_strings_do_not_make_a_file_a_template() {
    let (_, after) = xfmt(
        "a.yaml",
        "a:   '{{ x }}'\nb:   |\n    {{ y }}\nc:   ${{ z }}\n",
    );
    assert_eq!(after, "a: '{{ x }}'\nb: |\n  {{ y }}\nc: ${{ z }}\n");
}
