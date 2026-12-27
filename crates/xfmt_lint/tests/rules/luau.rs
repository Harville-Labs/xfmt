use crate::{
    support::{assert_fires, assert_only, assert_silent, lint},
    timing::finishes,
};

const FILE: &str = "src/Store.luau";
const TEST: &str = "src/Store.spec.luau";

#[test]
fn comments_for_tools_and_documentation_stay() {
    let kept = "--!strict\n--!native\n-- stylua: ignore\nf()\n-- selene: allow(unused_variable)\nf()\n--- Saves it.\n--[=[\n  @class Store\n]=]\nf()\n";
    assert_silent(FILE, "comment", &[kept]);
    assert_silent(FILE, "suppression", &[kept]);
    assert_fires(
        FILE,
        "comment",
        &[
            "-- adds one\nf()\n",
            "--[[ why ]] f()\n",
            "f() -- done\n",
            "---- a\nf()\n",
        ],
    );
}

#[test]
fn an_error_that_pcall_catches_has_to_be_read() {
    let fires = [
        "pcall(function() store:SetAsync(key, value) end)\n",
        "pcall(save, key)\n",
        "xpcall(save)\n",
    ];
    assert_fires(FILE, "swallowed-error", &fires);
    let silent = [
        "local ok, problem = pcall(save)\nprint(ok, problem)\n",
        "if not pcall(save) then retry() end\n",
        "xpcall(save, warn)\n",
        "pcall(function() part:Destroy() end)\n",
        "pcall(connection.Disconnect, connection)\n",
        "f()\n-- fine without it\npcall(save)\n",
        "local pcall = f\npcall(save)\n",
    ];
    assert_silent(FILE, "swallowed-error", &silent);
    assert_silent(TEST, "swallowed-error", &fires);
}

#[test]
fn old_calls_of_the_scheduler_are_reported() {
    let fires = [
        "wait(1)\n",
        "spawn(f)\n",
        "delay(1, f)\n",
        "local a = wait()\nprint(a)\n",
    ];
    assert_fires(FILE, "deprecated-call", &fires);
    let silent = [
        "task.wait(1)\ntask.spawn(f)\ntask.delay(1, f)\n",
        "local function wait() end\nwait()\n",
        "a.wait()\na:wait()\n",
    ];
    assert_silent(FILE, "deprecated-call", &silent);
    assert_silent("a.lua", "deprecated-call", &["wait(1)\n"]);
}

#[test]
fn a_cast_to_any_is_reported() {
    let fires = ["f(a :: any)\n", "local b = (a :: any) :: B\nprint(b)\n"];
    assert_fires(FILE, "untyped-escape", &fires);
    let silent = [
        "f(a :: unknown)\n",
        "f(a :: { any })\n",
        "local a: any = 1\nprint(a)\n",
    ];
    assert_silent(FILE, "untyped-escape", &silent);
}

#[test]
fn code_that_never_runs_is_reported() {
    let fires = [
        "local function f()\n error('a')\n return 1\nend\nf()\n",
        "do return end\nf()\n",
        "while true do f() end\ng()\n",
        "local function f()\n if a then return 1 else error('b') end\n g()\nend\nf()\n",
    ];
    assert_fires(FILE, "unreachable", &fires);
    let silent = [
        "if a then return end\nf()\n",
        "while true do if a then break end end\nf()\n",
        "while a do f() end\ng()\n",
        "local function error() end\nerror()\nf()\n",
        "if a then return elseif b then return end\nf()\n",
        "while true do repeat break until a end\n",
    ];
    assert_silent(FILE, "unreachable", &silent);
    assert_silent(
        "a.lua",
        "unreachable",
        &["goto a\ndo return end\n::a::\nf()\n"],
    );
}

#[test]
fn conditions_that_say_nothing_are_reported() {
    assert_fires(
        FILE,
        "constant-condition",
        &[
            "if false then f() end\n",
            "while nil do f() end\n",
            "local a = if true then 1 else 2\nprint(a)\n",
        ],
    );
    assert_silent(
        FILE,
        "constant-condition",
        &[
            "while true do f() end\n",
            "repeat f() until true\n",
            "if a then f() end\n",
        ],
    );
    assert_fires(
        FILE,
        "duplicate-case",
        &["if a == 1 then f() elseif b then g() elseif a == 1 then h() end\n"],
    );
    assert_silent(
        FILE,
        "duplicate-case",
        &["if a() then f() elseif a() then g() end\n"],
    );
    assert_fires(
        FILE,
        "same-operands",
        &["f(a.b and a.b)\n", "f(a or a)\n", "f(a <= a)\n"],
    );
    assert_silent(
        FILE,
        "same-operands",
        &[
            "f(a ~= a)\n",
            "f(a == a)\n",
            "f(a() or a())\n",
            "f(1 < 1)\n",
            "f(a and b or a)\n",
        ],
    );
    assert_fires(
        FILE,
        "identical-branches",
        &["if a then f() else f() end\n", "f(if a then b else b)\n"],
    );
    assert_silent(
        FILE,
        "identical-branches",
        &[
            "if a then f() else g() end\n",
            "if a then f() elseif b then f() end\n",
        ],
    );
    assert_fires(
        FILE,
        "empty-block",
        &["if a then end\n", "if a then f() else end\n"],
    );
    assert_silent(
        FILE,
        "empty-block",
        &["if a then\n -- fine\nend\n", "for _ in a do end\n"],
    );
    assert_fires(FILE, "self-assignment", &["local a = 1\na = a\n"]);
    assert_silent(
        FILE,
        "self-assignment",
        &[
            "local print = print\nprint(1)\n",
            "a.b = a.b\n",
            "a, b = b, a\n",
        ],
    );
}

#[test]
fn a_key_that_is_set_twice_is_reported() {
    let fires = ["f({ a = 1, b = 2, a = 3 })\n", "f({ a = 1, ['a'] = 2 })\n"];
    assert_fires(FILE, "duplicate-key", &fires);
    let silent = [
        "f({ a = 1, b = { a = 2 } })\n",
        "f({ [a] = 1, a = 2, 3, 3 })\n",
    ];
    assert_silent(FILE, "duplicate-key", &silent);
}

#[test]
fn a_format_takes_as_many_values_as_it_gets() {
    let fires = [
        "f(string.format('%s %d', a))\n",
        "f(('%.2f'):format(a, b))\n",
        "f(string.format('%s', a, b, c()))\n",
    ];
    assert_fires(FILE, "format-arguments", &fires);
    let silent = [
        "f(string.format('%s %d%%', a, b))\n",
        "f(string.format('%s %d', a()))\n",
        "f(('%s %s'):format(...))\n",
        "f(string.format(a, b))\n",
        "f(string.format('%*', b))\n",
        "f(date:format('%s'))\n",
    ];
    assert_silent(FILE, "format-arguments", &silent);
}

#[test]
fn text_that_runs_as_code_is_reported() {
    assert_fires(FILE, "dynamic-code", &["loadstring(a)()\n"]);
    assert_silent(
        FILE,
        "dynamic-code",
        &["loadstring('return 1')()\n", "a.loadstring(b)\n"],
    );
}

#[test]
fn tests_that_never_run_or_check_nothing_are_reported() {
    let skipped = [
        "itSKIP('a', function() f() end)\n",
        "describe.skip('a', function() f() end)\n",
        "it.only('a', function() f() end)\n",
        "describeFOCUS('a', function() f() end)\n",
        "xit('a', function() f() end)\n",
        "SKIP()\n",
    ];
    assert_fires(TEST, "skipped-test", &skipped);
    assert_silent(
        FILE,
        "skipped-test",
        &["xit('a', f)\n", "list.skip(1)\n", "test.skip(a)\n"],
    );
    assert_fires(TEST, "empty-test", &["it('a', function() end)\n"]);
    assert_silent(
        TEST,
        "empty-test",
        &[
            "it('a', function() f() end)\n",
            "describe('a', function() end)\n",
        ],
    );
}

#[test]
fn large_functions_and_deep_blocks_are_reported() {
    let long = |lines: usize| format!("local function f()\n{}end\nf()\n", "g()\n".repeat(lines));
    assert_only(FILE, "function-length", 1, &long(101), &long(100));
    assert_silent(TEST, "function-length", &[&long(101)]);
    let table = format!(
        "return function()\nreturn {{\n{}}}\nend\n",
        "1,\n".repeat(200)
    );
    assert_silent(FILE, "function-length", &[&table]);
    assert_only(
        FILE,
        "parameter-count",
        2,
        "local M = {}\nfunction M:a(b, c, d, e, f, g, h, i) end\n",
        "local M = {}\nfunction M.a(self, b, c, d, e, f, g, h, ...) end\n",
    );
    let nested = |depth: usize| "if a then\n".repeat(depth) + "f()\n" + &"end\n".repeat(depth);
    assert_only(FILE, "nesting", 5, &nested(5), &nested(4));
    let chain = "if a then f()\nelseif b then g()\nelseif c then h()\nelseif d then f()\nelseif e then g()\nend\n";
    assert_silent(FILE, "nesting", &[chain]);
}

#[test]
fn a_file_that_cannot_be_read_still_gets_the_other_rules() {
    assert_eq!(
        lint(FILE, "-- why\nlocal a = 1\nwait(1\n"),
        [("comment", 1)]
    );
}

#[test]
fn deep_or_repetitive_code_takes_linear_time() {
    let many = 30_000;
    let deep = 170;
    for source in [
        "local a = 1 ".repeat(many),
        "a = a ".repeat(many),
        "function a() end ".repeat(many),
        "function <".repeat(many),
        "function a(".repeat(many),
        "if a then ".repeat(many),
        "f(if a then ".repeat(many),
        "error() ".repeat(many),
        format!("if a then f() {} end", "elseif a then f() ".repeat(many)),
        format!("f({}a)", "a and ".repeat(many)),
        format!("f({{ {} }})", "a = 1, ".repeat(many)),
        format!("f(('{}'):format(a))", "%s".repeat(many)),
        "pcall(function() ".repeat(deep) + "f()" + &" end)".repeat(deep),
        "while true do ".repeat(deep) + &"f() ".repeat(many) + &"end ".repeat(deep),
        "do local a = 1 ".repeat(deep) + &"f(a) ".repeat(many) + &"end ".repeat(deep),
        "if a then ".repeat(deep) + &"f() ".repeat(many) + &"else f() end ".repeat(deep),
    ] {
        finishes(FILE, &source);
    }
}

#[test]
fn every_prefix_of_a_file_is_read_without_failing() {
    let source = "--!strict\n@native local function f<T>(a: T, ...: any): (T, number)\n  if local b = pcall(g) then return `{b}`, 1 elseif a then end\n  for i, v in { 1, x = 2, ['y'] = 3 } do a.b[i] += v end\n  repeat local c = if a then b else c until c :: any\n  function a.b:c(d) return ('%s'):format(d) end\nend\ntype A<B> = typeof(f) | { read x: B.C }\nexport type function t(a) return a end\nitSKIP('a', function() end)\n";
    for end in 0..source.len() {
        for path in ["a.luau", "a.lua"] {
            lint(path, &source[..end]);
            lint(path, &source[end..]);
        }
    }
}
