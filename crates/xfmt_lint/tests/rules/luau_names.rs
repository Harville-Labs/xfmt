use std::fs;

use xfmt_lint::Linter;

use crate::support::{assert_fires, assert_only, assert_silent, findings_of, lint};

const FILE: &str = "src/Store.luau";

#[test]
fn a_name_that_nothing_reads_is_reported() {
    let fires = [
        "local a = f()\n",
        "local a\n",
        "local function a() end\n",
        "local a, b = f()\nprint(a)\n",
        "local a = 0\na = 1\n",
        "local a = 0\na += 1\n",
        "local a = a()\n",
        "do local a = 1 end\nprint(tostring(1))\nlocal b = 1\nprint(b)\n",
        "local function f() local a = 1 end\nf()\n",
        "local a = 1\nlocal function f(a) return a end\nf(1)\n",
    ];
    assert_fires(FILE, "unused-variable", &fires);
    let silent = [
        "local a = f()\nprint(a)\n",
        "local _a = f()\nlocal _ = f()\n",
        "local a, b = f()\nprint(b)\n",
        "local a = {}\na.b = 1\n",
        "local a = {}\nfunction a.b() end\nfunction a:c() end\n",
        "local A = f()\nlocal b: A.B = f()\nprint(b)\n",
        "local a = f()\ntype B = typeof(a)\n",
        "for a, b in f() do end\nfor c = 1, 2 do end\nprint(function(d) end)\n",
        "export local a = 1\nexport function b() end\n",
        "repeat local a = f() until a\n",
        "if local a = f() then print(a) end\n",
        "local a = 1\nprint(`{a}`)\n",
        "local task = nil\n",
    ];
    assert_silent(FILE, "unused-variable", &silent);
    assert_silent(
        "a.lua",
        "unused-variable",
        &["local f <close> = open()\nlocal g = open()\nprint(g)\n"],
    );
}

#[test]
fn a_name_that_nothing_declares_is_reported_once() {
    assert_only(
        FILE,
        "undefined-name",
        2,
        "print(1)\nstore.save()\nstore.save()\n",
        "local store = require(script.Store)\nstore.save()\nstore.save()\n",
    );
    let fires = [
        "do local a = 1; print(a) end\nprint(a)\n",
        "local a = function() return b end\nprint(a)\n",
        "describe(1)\n",
        "return io\n",
    ];
    assert_fires(FILE, "undefined-name", &fires);
    let silent = [
        "game:GetService('Players')\nprint(Vector3.new(), task, vector, buffer, _G.a)\n",
        "local a = {}\nfunction a:b() return self end\n",
        "local function f() return f end\nf()\n",
        "a = 1\nprint(a)\n",
        "setfenv(1, {})\nprint(b)\n",
        "type A = B\nlocal c: D.E = nil\nprint(c)\n",
        "type function f(a) return types.optional(a) end\n",
        "local a = { b = 1 }\nprint(a.c, a:d())\n",
    ];
    assert_silent(FILE, "undefined-name", &silent);
    assert_silent("a.lua", "undefined-name", &["print(b)\n"]);
    assert_silent(
        "src/a.spec.luau",
        "undefined-name",
        &["describe('a', it)\n"],
    );
}

#[test]
fn a_global_that_a_file_makes_is_reported() {
    let fires = [
        "count = 1\ncount = 2\n",
        "function save() end\nsave()\n",
        "local function f() total = 1 end\nf()\n",
        "a, _ = f()\n",
        "count += 1\n",
    ];
    assert_fires(FILE, "implicit-global", &fires);
    let silent = [
        "local count\ncount = 1\n",
        "_ = f()\n",
        "local M = {}\nfunction M.save() end\nM.a = 1\nshared.a = 1\n",
        "local save\nfunction save() end\n",
        "print = warn\n",
    ];
    assert_silent(FILE, "implicit-global", &silent);
    assert_silent("a.lua", "implicit-global", &["count = 1\n"]);
}

#[test]
fn globals_of_a_luaurc_are_known_in_the_folders_below_it() {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("a/b")).unwrap();
    fs::write(
        folder.path().join("a/.luaurc"),
        "{ \"globals\": [\"store\"] }",
    )
    .unwrap();
    let mut linter = Linter::of_folder(folder.path());
    let mut count =
        |path: &str| findings_of(&mut linter, path, "store = 1\nprint(store, x)\n").len();
    assert_eq!((count("a/b/c.luau"), count("c.luau")), (1, 2));
}

#[test]
fn scopes_end_where_luau_ends_them() {
    let source = "for i = 1, 2 do\n    print(i)\nend\nprint(i)\nwhile f do\n    local j = 1\n    print(j)\nend\nprint(j)\n";
    let expected = [
        ("undefined-name", 4),
        ("undefined-name", 5),
        ("undefined-name", 9),
    ];
    assert_eq!(lint(FILE, source), expected);
}
