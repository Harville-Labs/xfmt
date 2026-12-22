# Where xfmt's C and C++ formatting differs from clang-format's

xfmt has its own C and C++ layout. clang-format picks line breaks by searching for the lowest
penalty, which is too slow for xfmt, so the two do not aim to match exactly.
`scripts/oracle_c.py` compares them, using clang-format 23.1.8 and one fixed style.

| Files | Files with the same bytes | Lines that match |
| --- | --- | --- |
| 2,516 files, mostly C | 61.8% | 86.8% |
| 2,246 C++ headers from Homebrew and Apple's libc++ | 60.6% | 97.4% |

Most of the differing C lines are number tables, which clang-format writes one number per line. The
numbers leave out the first difference below, which the script turns off to compare the rest.

## The style

The style is `scripts/clang-format.yaml`. It starts from LLVM with 100 columns, four spaces and
includes in their own order. These options differ from LLVM:

| Options | Reason |
| --- | --- |
| `BreakAfterOpenBracket*`, `BreakBeforeCloseBracket*`, `AlignAfterOpenBracket: false` | Code is indented by its structure, not by where a bracket happens to be. |
| `AlignOperands: DontAlign`, `BreakBeforeBinaryOperators: NonAssignment`, `BreakBinaryOperations: RespectPrecedence` | Each operand gets a line that starts with its operator. |
| `PackArguments`, `PackParameters: OnePerLine` | Arguments are all on one line or one per line. |
| `AccessModifierOffset: -4`, `IndentExternBlock: NoIndent` | Neither `public:` nor `extern "C"` adds a level. |
| `BreakTemplateDeclarations: Yes`, `PenaltyReturnTypeOnItsOwnLine` | `template <...>` has its own line. A return type does not, unless it must. |
| `KeepEmptyLines`, `InsertNewlineAtEOF` | Blocks and files start and end without blank lines. |
| `BreakStringLiterals: false`, `ReflowComments: IndentOnly`, `SkipMacroDefinitionBody`, `FixNamespaceComments: false`, `SortUsingDeclarations: Never` | Text, comments, macro bodies and order are the author's. |

## A call that is the only argument shares its brackets' line

clang-format:

```c
if (!get_extension(
        &client_hello_inner, &ext_list_wrapper, TLSEXT_TYPE_ech_outer_extensions, &an_alert
    ))
    return;
```

xfmt:

```c
if (!get_extension(
    &client_hello_inner, &ext_list_wrapper, TLSEXT_TYPE_ech_outer_extensions, &an_alert
))
    return;
```

Reason: one level of indentation less. xfmt does the same in Python.

## Tables of short values fill their lines

clang-format:

```c
static const uint8_t kA[] = {
    0x01,
    0x02,
    0x03,
```

xfmt:

```c
static const uint8_t kA[] = {
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10,
```

Reason: a table with one number per line is hundreds of lines that nobody can read.

## A list that breaks opens with a line of its own

clang-format:

```c
    {"AES-128, 22-byte input",
        "9B197DD1E8C5609D6E67C3E37C62C72E",
        "84D7F30754ED987BAB0BF3506BEB09CF"}
```

xfmt:

```c
    {
        "AES-128, 22-byte input",
        "9B197DD1E8C5609D6E67C3E37C62C72E",
        "84D7F30754ED987BAB0BF3506BEB09CF"
    }
```

Reason: all items line up, and the list looks like every other broken bracket.

## Long conditional expressions are indented, not aligned

clang-format:

```c
const char *name = connection_is_active(connection) ? connection_get_name(connection)
                                                    : fallback_name(connection, inactive);
```

xfmt:

```c
const char *name = connection_is_active(connection)
    ? connection_get_name(connection)
    : fallback_name(connection, inactive);
```

Reason: the layout does not depend on the length of the condition.

## A long comment does not break the code before it

clang-format:

```c
int x =
    1; // the reason for this value, which is far too long to share a line of one hundred columns
```

xfmt:

```c
int x = 1; // the reason for this value, which is far too long to share a line of one hundred columns
```

Reason: the break makes the code harder to read, and the comment is still too long.

## Strings and inline assembly are indented like other arguments

clang-format:

```c
__asm__("global.get ts_language_context_id\n"
        "local.set %0\n"
    : "=r"(result));
```

xfmt:

```c
__asm__(
    "global.get ts_language_context_id\n"
    "local.set %0\n"
    : "=r"(result)
);
```

Reason: nothing is aligned to an opening bracket.

## `else if` conditions are laid out like `if` conditions

clang-format:

```c
else if (
    connection_is_active(connection_number_one)
    && connection_is_active(connection_number_two)
    && ready
)
    c();
```

xfmt:

```c
else if (connection_is_active(connection_number_one)
    && connection_is_active(connection_number_two)
    && ready)
    c();
```

Reason: clang-format writes the same condition after a plain `if` the way xfmt does.

## Macros that end a definition end their line

clang-format does not see that `ITEMS_END(x)` ends a definition when no semicolon follows. It
indents each following macro further. xfmt starts the next line at the margin:

```c
ASN1_SEQUENCE(SPKAC) = {
    ASN1_SIMPLE(SPKAC, pubkey, X509_PUBKEY),
} ASN1_SEQUENCE_END(SPKAC)

IMPLEMENT_ASN1_FUNCTIONS_const(SPKAC)
```

## A parameter's pointer binds to its name after a macro too

clang-format writes `const STACK_OF(T) * nval`. xfmt writes `const STACK_OF(T) *nval`, as it does
for any other type.

## Long declarations break before the name

When nothing is between the parentheses of a declaration that is too long, clang-format breaks inside
the template arguments of the return type or the class. xfmt breaks before the function's name:

```cpp
simdjson_inline simdjson_result<uint64_t>
simdjson_result<westmere::ondemand::value>::get_uint64() noexcept {
```

## Closing angle brackets that touch are never parted

A `>>` in the source stays one token, so xfmt never puts a line break inside it. The last item of a
broken list of template arguments may therefore end in `>>`.

## Code that is kept as it is

xfmt does not touch these:

- the body of a macro, except that `#define` starts at the margin;
- code after `#if 0` and in other branches that are never compiled;
- code between `// clang-format off` and `// clang-format on`. When that code opens a bracket it does
  not close, xfmt keeps the lines up to the one that closes it.

## Files that are refused

xfmt leaves a file alone and says why when it holds unresolved merge conflicts, digraphs such as
`<:`, Objective-C, assembly, brackets that don't match, or code nested more than 200 levels deep.
After formatting, it reads the result again and refuses it unless every token and comment is the same
and in the same order.

## Files clang-format can't format

Three files in the comparison are one table of about 9,500 lines each. clang-format needs about 1.5 GB
for each, which is the comparison's limit, so between one and three of them fail from run to run.
It keeps every state of its search until a statement ends, so memory grows with the
length of the statement. LLVM's own style needs three times as much per line as the one above.
