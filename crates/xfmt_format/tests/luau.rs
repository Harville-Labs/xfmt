#![allow(clippy::unwrap_used)]

mod common;

use common::{file_formats, format_file, format_styled};
use xfmt_format::Style;

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.luau", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[test]
fn statements_are_spaced_and_indented() {
    formats(
        r"local a,b = 1,.5; local c = 3 ;
const K='it\'s'
if (a and b) then return 1 elseif not c then return
else
	x+=1 end


while x>1 do x-=1 continue end
repeat local y=f'x'..g[[y]] until (y==3)
for i=1,10,2 do end
for k,v in pairs{1,2} do print(k,v) break end
do local z = - -x end
",
        r#"local a, b = 1, 0.5
local c = 3
const K = "it's"
if a and b then
    return 1
elseif not c then
    return
else
    x += 1
end

while x > 1 do
    x -= 1
    continue
end
repeat
    local y = f("x") .. g([[y]])
until y == 3
for i = 1, 10, 2 do
end
for k, v in pairs({ 1, 2 }) do
    print(k, v)
    break
end
do
    local z = - -x
end
"#,
    );
}

#[test]
fn functions_and_attributes_are_spaced() {
    formats(
        "@native
function M.foo<T,U...>(self:Foo<T>,x:number?,...:U...):(number,string) return x,... end
@[deprecated {use='b'},native] local function a() end
export function f() end
local f = @native function(a) return a end
function a.b:c() end
",
        "@native
function M.foo<T, U...>(self: Foo<T>, x: number?, ...: U...): (number, string)
    return x, ...
end
@[deprecated { use = \"b\" }, native]
local function a() end
export function f() end
local f = @native function(a)
    return a
end
function a.b:c() end
",
    );
}

#[test]
fn types_are_spaced() {
    formats(
        "export type Foo<T=number,U...=...any> = {read x:T,[string]:number;write y:(number,...string)->(),}
type function pairs2(x:type) return x end
type A='a'|nil
type B = <T>(T,b:string)->(T)
type C = typeof(f(1))&D.E<T...>&{number}
type D = { read F }
local a = (y::any)+f<<number>>(1)
",
        "export type Foo<T = number, U... = ...any> = {
    read x: T,
    [string]: number,
    write y: (number, ...string) -> (),
}
type function pairs2(x: type)
    return x
end
type A = \"a\" | nil
type B = <T>(T, b: string) -> T
type C = typeof(f(1)) & D.E<T...> & { number }
type D = { read F }
local a = (y :: any) + f<<number>>(1)
",
    );
}

#[test]
fn conditions_can_declare_a_name() {
    formats(
        "if local x:number=f() then g(x) elseif const y=h() then end
while local line=next() do end
local z=if local x=f() then x else 1
",
        "if local x: number = f() then
    g(x)
elseif const y = h() then
end
while local line = next() do
end
local z = if local x = f() then x else 1
",
    );
}

#[test]
fn values_in_a_text_are_formatted_on_one_line() {
    formats(
        "local s = `a  {b+1}, { {1,2} } \\{ {f(
    x,'y')}`\n",
        "local s = `a  {b + 1}, { { 1, 2 } } \\{ {f(x, \"y\")}`\n",
    );
}

#[test]
fn a_table_stays_open_if_its_first_item_has_its_own_line() {
    formats(
        "local a = {1,2,x=3,['b c']=4,[ [[z]] ]=5,}
local b = {
1; 2}
local c = {}
",
        "local a = { 1, 2, x = 3, [\"b c\"] = 4, [ [[z]] ] = 5 }
local b = {
    1,
    2,
}
local c = {}
",
    );
}

#[test]
fn functions_and_tables_share_the_brackets_of_a_call() {
    formats(
        r#"foo:connect(function(x) print(x) end)
task.spawn(function(a) return a end, 1, 2)
assert(not pcall(function() error() end))
game:GetService("Players").PlayerAdded:Connect(function(player: Player) player:Kick() end)
local new = Create("Frame", {Name = "x", Size = UDim2.new(1,0,1,0), Color = Color3.fromRGB(1,2,3), Parent = thing})
Create("Frame", {
Name = "x"}, {child})
"#,
        r#"foo:connect(function(x)
    print(x)
end)
task.spawn(function(a)
    return a
end, 1, 2)
assert(not pcall(function()
    error()
end))
game:GetService("Players").PlayerAdded:Connect(function(player: Player)
    player:Kick()
end)
local new = Create("Frame", {
    Name = "x",
    Size = UDim2.new(1, 0, 1, 0),
    Color = Color3.fromRGB(1, 2, 3),
    Parent = thing,
})
Create("Frame", {
    Name = "x",
}, { child })
"#,
    );
}

#[test]
fn long_code_breaks() {
    formats(
        r#"local result = someObject:methodOne(aaaaaaaaaaaaaaaaaaaa):methodTwo(bbbbbbbbbbbbbbbbbbbb):methodThree(ccccccccccc)
callSomething(argumentNumberOne, argumentNumberTwo, argumentNumberThree, argumentNumberFour, argumentFive)
local instance = Instance.new("SomethingVeryLong", anotherArgumentThatIsLong, yetAnotherOneThatIsLong)
local cond = aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa and bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb or cccccccccccccccc
if aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa and bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb or cccccccccccccccc then end
local w = if aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa then bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb else eeeeeeeeeeeeeeeeeeee
type Long = "aaaaaaaaaaaaaaaaaaaaaaa" | "bbbbbbbbbbbbbbbbbbbbbbbbbbbb" | "cccccccccccccccccccccccc" | "ddd"
"#,
        r#"local result = someObject
    :methodOne(aaaaaaaaaaaaaaaaaaaa)
    :methodTwo(bbbbbbbbbbbbbbbbbbbb)
    :methodThree(ccccccccccc)
callSomething(
    argumentNumberOne,
    argumentNumberTwo,
    argumentNumberThree,
    argumentNumberFour,
    argumentFive
)
local instance =
    Instance.new("SomethingVeryLong", anotherArgumentThatIsLong, yetAnotherOneThatIsLong)
local cond = aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa and bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
    or cccccccccccccccc
if
    aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa and bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
    or cccccccccccccccc
then
end
local w = if aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
    then bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
    else eeeeeeeeeeeeeeeeeeee
type Long =
    "aaaaaaaaaaaaaaaaaaaaaaa"
    | "bbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    | "cccccccccccccccccccccccc"
    | "ddd"
"#,
    );
}

#[test]
fn the_width_of_a_level_and_of_a_line_can_be_set() {
    let style = Style {
        indent_width: Some(2),
        line_width: 40,
        ..Style::default()
    };
    let source = "if a then callSomething(argumentOne, argumentTwo, three) end\n";
    let expected = "if a then
  callSomething(
    argumentOne,
    argumentTwo,
    three
  )
end
";
    assert_eq!(format_styled("a.luau", source, style).unwrap(), expected);
}

#[test]
fn lua_has_labels_attributes_and_bit_operators() {
    file_formats(
        "a.lua",
        "#!/usr/bin/lua
local f<close>, n <const> = io.open'a', 0x1p-4
::top:: goto top
x = a&b|c~d<<1>>~2 // 3
",
        "#!/usr/bin/lua
local f <close>, n <const> = io.open(\"a\"), 0x1p-4
::top::
goto top
x = a & b | c ~ d << 1 >> ~2 // 3
",
    );
}

#[test]
fn files_that_only_declare_types_are_left_alone_on_purpose() {
    let error = format_file("a.d.luau", "declare x: number\n").unwrap_err();
    assert!(error.is_intended());
    stays("local declare = 1\ndeclare(declare)\n");
}

#[test]
fn words_that_are_keywords_elsewhere_are_names() {
    stays(
        "local type, export, continue, const = 1, 2, 3, 4\ntype(export)\ncontinue()\nconst = 5\n",
    );
}
