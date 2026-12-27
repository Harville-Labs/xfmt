#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.luau", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[track_caller]
fn refuses(source: &str, line: usize, reason: &str) {
    let error = format_file("a.luau", source).unwrap_err();
    let at = source[..error.offset].matches('\n').count() + 1;
    assert_eq!((at, error.reason.contains(reason)), (line, true), "{error}");
}

#[test]
fn comments_stay_where_they_are() {
    formats(
        "--!strict
--[=[
  Docs.
]=]
local a = f(--[[ one ]] b, c --[[ two ]]) -- three
g(a, -- four
b)
local t = { -- five
  a = 1, -- six

  -- seven
}
if a and -- eight
 b then -- nine
 -- ten
end
return function() -- eleven
end
-- twelve
",
        "--!strict
--[=[
  Docs.
]=]
local a = f(--[[ one ]] b, c --[[ two ]]) -- three
g(
    a, -- four
    b
)
local t = { -- five
    a = 1, -- six

    -- seven
}
if
    a -- eight
    and b
then -- nine
    -- ten
end
return function() -- eleven
end
-- twelve
",
    );
}

#[test]
fn a_comment_as_deep_as_an_else_belongs_to_it() {
    stays(
        "if a then
    b()
    -- about the block

-- about the other case
elseif c then
    d()
    -- about the block
else
end
",
    );
}

#[test]
fn a_block_comment_after_a_line_comment_gets_its_own_line() {
    formats(
        "f('' -- a\n--[[ b ]])\n",
        "f(\n    \"\" -- a\n    --[[ b ]]\n)\n",
    );
}

#[test]
fn comments_on_two_lines_before_a_then_keep_their_order() {
    formats(
        "if a--[[ b ]]\n--[[ c ]]then d() end\n",
        "if\n    a --[[ b ]]\n    --[[ c ]]\nthen\n    d()\nend\n",
    );
}

#[test]
fn files_with_mistakes_are_left_alone() {
    refuses("local a = 1\nf(\n", 3, "a value should stand here");
    refuses("local a = \"b\n", 1, "never ends");
    refuses("local a = 1\n--[[ b\n", 2, "never ends");
    refuses("local a = 1 +\n", 2, "a value should stand here");
    refuses("if a then\n", 2, "`end` should end this `if`");
    refuses("a = 1\nend\n", 2, "any block");
    refuses("a\n", 2, "isn't a statement");
    refuses("local a = `{{b}}`\n", 1, "should");
    refuses("class A end\n", 1, "isn't a statement");
}

#[test]
fn marked_code_stays_as_it_is() {
    stays("-- stylua: ignore\nlocal matrix = {\n  1,0,\n  0,1}\nlocal a = 1\n");
    stays(
        "-- stylua: ignore start\nlocal  a=1\n\nlocal  b=1\n-- stylua: ignore end\nlocal c = 1\n",
    );
    stays("do\n    local a = 1\n    -- stylua: ignore start\n    local  b=1\nend\nlocal c = 1\n");
    stays("local t = {\n    -- stylua: ignore\n    a  = {1,2},\n    b = { 1, 2 },\n}\n");
}

#[test]
fn a_semicolon_stays_before_a_line_that_would_go_on_with_the_statement() {
    formats("local a = b;\n(c)()\nd();;\n", "local a = b;\n(c)()\nd()\n");
}

#[test]
fn two_minus_signs_never_become_a_comment() {
    formats("a = b - - c\nd = -(-e)\n", "a = b - -c\nd = -(-e)\n");
    formats("a = - - - c\n", "a = - - -c\n");
}

#[test]
fn texts_keep_their_line_breaks_and_escapes() {
    stays("local a = [==[\n  x ]]\n]==]\nlocal b = \"a\\\n  b\\z\n  c\"\nlocal c = '\"'\n");
}

#[test]
fn hostile_input_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "(",
        "[",
        "{",
        "}",
        "x.y",
        "x(",
        ":x()",
        "x:y(",
        "- ",
        "not ",
        "a+",
        "a*b+",
        "a..",
        "a^",
        "function() ",
        "if x then ",
        "if x then\nelse",
        "elseif x then ",
        "else ",
        "x=",
        "a<",
        "<<",
        "--[[]]",
        "--\n",
        "x,",
        "--[[ a ]] ",
        "\n",
        "`",
        "`{",
        "\"",
        "[[",
        "[=[",
        "--[[",
        "--[=[\n",
        ";",
        "x()\n",
        "--a\n\n",
        "x --[[a]] ",
        "...",
        "for x in ",
        "repeat ",
        "until x ",
        "@a ",
        "a :: ",
        "a | ",
        "a & ",
        "? ",
        "() -> ",
        "{x: ",
        "local a = ",
        "type A = ",
        "f{",
        "f''",
        "-- stylua: ignore start\n",
        "-- stylua: ignore\nx()\n",
        "if a then b else ",
        "{{},",
        "\"\\",
    ];
    let starts = ["", "local x = ", "local x: ", "local function f()\n", "x("];
    for start in starts {
        for fragment in fragments {
            for end in ["", " end\n", ")\n"] {
                let source = start.to_owned() + &fragment.repeat(10_000) + end;
                let begin = Instant::now();
                let _ = format_file("a.luau", &source);
                let time = begin.elapsed();
                assert!(
                    time < Duration::from_secs(5),
                    "{start:?} {fragment:?}: {time:?}"
                );
            }
        }
    }
}

#[test]
fn code_that_is_nested_as_deeply_as_allowed_fits_on_the_stack() {
    let nested = [
        ("local x = ", "(", "1", ")"),
        ("local x = ", "f(", "1", ")"),
        ("local x = ", "{", "1", "}"),
        ("local x = ", "-", "1", ""),
        ("local x = ", "a^", "1", ""),
        ("local x = ", "function() return ", "1", " end"),
        ("local x = ", "if a then b else ", "1", ""),
        ("local x = ", "`{", "1", "}`"),
        ("local x: ", "{", "number", "}"),
        ("local x: ", "A<", "number", ">"),
        ("local x: ", "() -> ", "number", ""),
        ("", "if x then\n", "f()", "\nend"),
        ("", "do ", "f()", " end"),
        ("", "f(function() ", "g()", " end)"),
    ];
    for (start, open, middle, close) in nested {
        for depth in [40, 60, 90, 120, 178, 179, 180, 5_000] {
            let source = format!(
                "{start}{}{middle}{}\n",
                open.repeat(depth),
                close.repeat(depth)
            );
            if let Ok(text) = format_file("a.luau", &source) {
                assert_eq!(format_file("a.luau", &text).unwrap(), text);
            }
        }
    }
}
