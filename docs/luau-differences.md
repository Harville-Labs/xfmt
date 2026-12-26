# Luau layout

xfmt lays out Luau much like `StyLua` 2.7 does with spaces and 100 columns. It writes calls with parentheses, prefers double quotes, and keeps the blank lines and open tables that you chose. Of the lines in 2,743 files from open source projects, 98% come out the same, apart from the differences below.

Luau here means `.luau` files. `.lua` files get the same layout, whether they hold Luau or Lua 5.1 to 5.4.

## Indentation is always spaces

StyLua uses tabs by default. xfmt indents with 4 spaces, and [`indent-width`](configuration.md#indentation-and-line-width) sets another number.

## The last table or function of a call shares its brackets

StyLua moves every argument to a line of its own when a table comes after other arguments and the call is too long.

StyLua:

```lua
local label = create(
    "TextLabel",
    { Name = "Title", Text = "Welcome to the store", Size = UDim2.fromScale(1, 0.2), Parent = frame }
)
```

xfmt:

```lua
local label = create("TextLabel", {
    Name = "Title",
    Text = "Welcome to the store",
    Size = UDim2.fromScale(1, 0.2),
    Parent = frame,
})
```

The same holds for a call that is the only argument of another call, and for a type of a table that is the only parameter. Reason: the extra level says nothing.

## Values in a text stay on one line

In `` `{name} has {count + 1}` ``, xfmt spaces the code between the braces, but never breaks it. A line that is too long because of such a text stays long.

## Parentheses and semicolons

- xfmt drops parentheses around a whole condition, a second pair around the same value, and those around a single type that a function returns. It keeps every other pair, as in `(a and b) or c`, and those around a call, which cut its results down to one.
- It drops semicolons, except before a line that starts with `(`. Without one, Luau would read the two lines as one call.

## A second run never changes anything

For a few files, StyLua changes its own result when it runs again. xfmt goes straight to a result that stays.

## Files and code it leaves alone

- The statement or field after `-- stylua: ignore`, and the code between `-- stylua: ignore start` and `-- stylua: ignore end`.
- Files with `declare`, which describe a program to the type checker.
- Files that aren't valid Luau or Lua, such as those in the dialect of FiveM, and `class` blocks, which Luau doesn't accept yet.
- `.lua` files with the type arguments of Luau, as in `f<<number>>(1)`. In Lua, `<<` is an operator.
- Files where two braces open a value in a text, as in `` `{{1}}` ``. Luau rejects those too.
- Code that is nested more than 180 levels deep.

xfmt doesn't read `stylua.toml` or `.styluaignore`. Copy the files that they leave out into [`exclude`](configuration.md#exclude-files).
