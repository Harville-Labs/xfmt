#![allow(clippy::unwrap_used)]

mod support;

use std::{fs, path::Path, process::Command};

use self::support::folder;

const COPY: &str = "local function a(rows: { number }, most: number): number
    local total = 0
    for _, row in rows do
        local value = if row > most then most else row
        if value > 10 then
            total += value * 2
        end
    end
    return total
end

return { a = a }
";

fn run(folder: &Path, arguments: &[&str]) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let places = text.lines().filter_map(|line| line.split_once(": "));
    places.map(|(place, _)| place.to_owned()).collect()
}

fn copies(left: &str, right: &str) -> Vec<String> {
    let folder = folder(&[("a.luau", left), ("b.luau", right)]);
    run(folder.path(), &["--check", "a.luau", "b.luau"])
}

#[test]
fn copies_are_found_past_values_that_have_no_end() {
    let other = COPY
        .replace("function a", "function b")
        .replace("a = a", "b = b")
        .replace("total", "sum")
        .replace("value", "item");
    assert_eq!(copies(COPY, &other), ["b.luau:1:16 copied-code"]);
    assert_eq!(copies(COPY, &other.replace("* 2", "* 3")), [""; 0]);
}

#[test]
fn fields_that_make_different_things_are_no_copies() {
    let field = |name: &str| {
        format!(
            "    {name} = function(values)
        local made = {name}.new()
        for key, value in values do
            made[key] = value
        end
        return made
    end,
"
        )
    };
    let source = format!(
        "return {{\n{}{}}}\n",
        field("RaycastParams"),
        field("OverlapParams")
    );
    assert_eq!(copies(&source, "return 1\n"), [""; 0]);
}

#[test]
fn the_settings_of_luau_change_its_files_only() {
    let folder = folder(&[
        (
            "xfmt.toml",
            "[language.luau]\nindent-width = 2\nallow = { deprecated-call = \"kept for old servers\" }\n",
        ),
        ("a.luau", "if a then wait() end\n"),
        ("b.lua", "if a then wait() end\n"),
    ]);
    assert_eq!(run(folder.path(), &["."]), ["./a.luau:1:4 undefined-name"]);
    let read = |name: &str| fs::read_to_string(folder.path().join(name)).unwrap();
    assert_eq!(read("a.luau"), "if a then\n  wait()\nend\n");
    assert_eq!(read("b.lua"), "if a then\n    wait()\nend\n");
}
