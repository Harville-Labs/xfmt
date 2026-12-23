# Languages

| Languages | What xfmt does |
|---|---|
| Python, TypeScript, JavaScript, Rust, C, C++, YAML, TOML | Formats and lints |
| Svelte, Vue | Formats and lints the scripts, and leaves the markup and styles as they are |
| Go, Java, Kotlin, Swift, C#, Zig, CSS, SQL, Protobuf, HCL, Terraform | Removes trailing spaces and extra blank lines at the end, and reports comments and long files |
| Shell, Dockerfile, Lua, HTML, XML | Reports comments and long files |
| Everything else, such as JSON, Markdown, Ruby and PHP | Nothing yet |

Some rules also cover Go, Java, Kotlin, Swift, C# and Zig. [The rules](rules.md) name them.

## Files it can't format

xfmt reads its own result back and compares it with the original before it writes a file. If the two could mean something else, or it can't read the file at all, it leaves the layout alone, still lints the file, and says why:

```text
config.yaml:12:3 format: Left unformatted because ...
```

Templates that aren't valid until something renders them, such as Helm charts, are left alone without a message.
