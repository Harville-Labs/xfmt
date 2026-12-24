# Swift layout

xfmt lays out Swift like `swift-format` 603 does with its default configuration: 2 spaces, 100 columns, and the line breaks you chose where they fit. Of 420 files from real projects, 99.5% come out the same, apart from the differences below.

## xfmt changes the layout only

`swift-format` also rewrites code. It sorts imports, moves `public` from an extension to its members, removes semicolons and parentheses, and splits `var a = 1, b = 2`. xfmt never adds, removes or moves a word when it formats. The one exception is the comma after the last element of an array or a dictionary, which it writes when the elements take more than one line.

[The rules](rules.md) report some of the rest, and [one of them](#imports) sorts imports.

## A call that is the only argument shares its brackets

`swift-format` does this for an array, a dictionary or a closure. xfmt also does it for a call that takes more than one line.

swift-format:

```swift
let image = make(
  Image(
    width: width,
    height: height
  ))
```

xfmt:

```swift
let image = make(Image(
  width: width,
  height: height
))
```

Reason: the extra level says nothing.

## A second run never changes anything

For a few files, `swift-format` changes its own result when it runs again. xfmt goes straight to the result that `swift-format` settles on.

## Comments keep their order

- `swift-format` moves a comment after an operator to the line before the operator, and can swap two comments that way. xfmt moves them together.
- `f(/* nothing */)` gets no space before the comment.

## Arguments of rare attributes stay as they are

This covers `@_dynamicReplacement`, `@differentiable`, `@_specialize` and a few others. If the arguments take more than one line, xfmt leaves the file alone.

## Imports

The rule `unsorted-imports` sorts the imports at the top of a file into the four groups of `swift-format`: modules, single declarations such as `import class A.B`, `@_implementationOnly`, and `@testable`. It drops an import that is there twice. Three things differ:

- An import below other code, such as an `#if`, stays where it is.
- A missing blank line between two groups is no finding on its own. Sorting adds it.
- If a comment is right above the first import and that import would move, xfmt reports the order and leaves it to you, because the comment may be about the file or about the import.

## Files and code it leaves alone

- Code after `// swift-format-ignore`, and files with `// swift-format-ignore-file`.
- Files that aren't valid Swift.
- Code that is nested more than 150 levels deep.
