# Where xfmt's Rust formatting differs from rustfmt's

xfmt writes what `rustfmt --edition 2024 --config max_width=100` writes, apart from the cases
below. `scripts/oracle_rust.py` compares the two. With rustfmt 1.11.0 on 40,098 files from published
crates, 96.8% come out the same byte for byte. The rest are the cases below.

## A struct in a field opens on the line of its field

This affects patterns such as the ones that `if let` and `match` take apart.

rustfmt:

```rust
if let Event::Key {
    event:
        KeyEvent {
            physical_key: PhysicalKey::Code(code),
            ..
        },
    ..
} = event
```

xfmt:

```rust
if let Event::Key {
    event: KeyEvent {
        physical_key: PhysicalKey::Code(code),
        ..
    },
    ..
} = event
```

Reason: the line break after the colon adds a level that says nothing. rustfmt itself does not add
it when the same code is an expression.

## Lines stay within the line width

rustfmt miscounts the indentation of some lines and lets them pass the line width: the head of an
`impl` inside a module, a return type of nested generics, a call with generic arguments, and an
`impl Trait + ...` that a function returns. xfmt breaks these lines.

rustfmt, with a second line of 102 columns:

```rust
        r#type: UserType,
    ) -> windows_core::Result<windows_future::IAsyncOperation<windows_collections::IVectorView<User>>>
    {
```

xfmt:

```rust
        r#type: UserType,
    ) -> windows_core::Result<
        windows_future::IAsyncOperation<windows_collections::IVectorView<User>>,
    > {
```

## Empty parentheses stay closed

When the generic arguments before `()` reach the end of the line, rustfmt breaks between the
parentheses. xfmt breaks between the generic arguments.

rustfmt:

```rust
base__: windows_core::IInspectable_Vtbl::new::<Identity, IObservableVector<T>, OFFSET>(
),
```

xfmt:

```rust
base__: windows_core::IInspectable_Vtbl::new::<
    Identity,
    IObservableVector<T>,
    OFFSET,
>(),
```

A function with a very long name and no parameters is the opposite case. rustfmt keeps `()` on the
line and writes ` {` on a line of its own, indented by one column. xfmt writes `(` and then `) {`.

## A comment on its own line stays there

In a list with several items to a line, rustfmt moves a comment from its own line to the end of the
line before. The comment then seems to describe the wrong items. xfmt leaves it where it is.

```rust
let bits = [
    true, false, true, true, true, false, false, true,
    // 0b00011101
    true, false, true, true, true, false, false, false,
];
```

## Rows of a table stay whole

In a list with several items to a line, rustfmt counts the comma of the last item twice when a
comment follows. A row that just fits then loses its last item to a line of its own. xfmt keeps the
row on one line.

## Macros keep every token

Inside the call of a macro, xfmt changes only spaces and line breaks, also those in doc comments. A
macro can see each of its tokens, and `assert!` prints them. In there rustfmt also adds and removes
commas, semicolons and braces, sorts imports, and loses a comment before the closing parenthesis.

rustfmt adds braces:

```rust
variant_from_value!(IUnknown, VT_UNKNOWN, punkVal, |v: IUnknown| {
    ManuallyDrop::new(Some(v))
});
```

xfmt:

```rust
variant_from_value!(
    IUnknown,
    VT_UNKNOWN,
    punkVal,
    |v: IUnknown| ManuallyDrop::new(Some(v))
);
```

A call whose tokens the style would change in some other way stays as it is in the source.

`vec!` is the exception. The standard library defines it and it only reads expressions, so its items
follow the style like other code.

The rules inside `macro_rules!` stay as they are, because nothing says what their tokens become.
rustfmt formats the ones that look like code.

## A `loop` keeps its semicolon

rustfmt removes the semicolon after `loop { ... }`. At the end of a block that changes its value:
`let x = { loop { break 5 }; };` makes `x` `()`, and without the semicolon `x` is `5`. xfmt keeps
it. Both remove it after `for` and `while`, whose value is always `()`.

## The alternatives of a pattern in a macro get a line each

rustfmt gives up on `matches!(x, 'a'..='z' | 'A'..='Z' | ...)` when a range is followed by `|`, and
leaves the call as it is. xfmt formats it, with one alternative on each line if it does not fit.

## Long byte strings do not stop the formatter

When a byte string or a C string is too long for its line, rustfmt leaves the whole statement or
list as it is. xfmt formats the rest of it, as rustfmt does for other strings.

## An attribute that holds a long string opens on one line

rustfmt puts a string that spans lines on its own line inside `#[name(...)]`. xfmt writes
`#[name(r#"` and `"#)]`, so the text is not pushed away from its attribute.

## A guard keeps an empty body on its line

When a guard is on its own line and the body is empty, xfmt writes `if condition => {}`. rustfmt
can write `{` and `}` on two lines.

## Files always end up with Unix line endings

rustfmt keeps `\r\n` in a file that uses it. xfmt writes `\n`, so a repository has one line ending.

## Comments lose the spaces at the end of a line

rustfmt keeps them in some comments beside code.

## Rare layouts that are not matched yet

These are gaps, not choices. The result means the same and is stable.

- A string or path that barely fits, or barely does not, can end up on the other side of the limit.
- A long operand inside an index can break at a different place.
- A type alias for a function pointer with a long name stays on the line of its `=`.
- A chain that starts with a block can break at a different call.
- Comments after code with wide characters can line up in a different column.

## What xfmt refuses to format

xfmt leaves a file as it is, and says where and why, when it cannot be sure of the result:

- a syntax error, or syntax that no edition of Rust has
- code nested more than 160 levels deep, or an expression built from more than 500 levels
- a result that does not read back with the same tokens and comments

A single statement or item stays as it is, and the rest of the file is formatted, when it holds
something that no layout can fit in the line width. rustfmt does the same.
