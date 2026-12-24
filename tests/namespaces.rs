#![allow(clippy::unwrap_used)]

mod support;

use std::process::Command;

use self::support::folder;

const TABLES: &str = "export const users = 1;\nexport const teams = 2;\n";

/// The exports that xfmt calls dead when one file imports them from `./all`.
fn dead(user: &str) -> Vec<String> {
    let folder = folder(&[
        (".git/HEAD", ""),
        ("package.json", "{ \"private\": true }\n"),
        ("src/tables.ts", TABLES),
        ("src/all.ts", "export * from \"./tables\";\n"),
        ("src/main.ts", user),
    ]);
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(["--check", "."])
        .current_dir(folder.path())
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let lines = text.lines().filter(|line| line.contains(" dead-code: "));
    let names = lines.filter_map(|line| line.split('`').nth(1));
    names.map(str::to_owned).collect()
}

#[test]
fn a_namespace_that_is_handed_on_whole_uses_every_export() {
    for user in [
        "import * as schema from \"./all\";\n\nconnect({ schema });\n",
        "import * as schema from \"./all\";\n\nconnect(schema);\n",
        "import * as schema from \"./all\";\n\nexport type Schema = typeof schema;\n",
        "import * as schema from \"./all\";\n\nuse(schema[name]);\n",
    ] {
        assert_eq!(dead(user), [""; 0], "{user}");
    }
}

#[test]
fn a_namespace_whose_members_are_named_uses_only_those() {
    let user = "import * as schema from \"./all\";\n\nconnect(schema.users);\n";
    assert_eq!(dead(user), ["teams"]);
}
