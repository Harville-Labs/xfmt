# Languages

| Languages | What xfmt does |
|---|---|
| Python, TypeScript, JavaScript, Rust, Swift, C, C++, Go, Luau, Lua, shell, YAML, TOML, JSON, CSS, Dockerfile, Terraform, HCL | Formats and lints |
| Svelte, Vue | Formats the scripts, [markup and styles](component-differences.md), and lints the scripts and the classes |
| Java, Kotlin, C#, Zig, SQL, Protobuf | Removes trailing spaces and extra blank lines at the end, and reports comments, long files and long functions |
| Zsh, HTML, XML | Reports comments and long files |
| Everything else, such as Markdown, Ruby and PHP | Nothing yet |

Some rules also cover Java, Kotlin, C# and Zig. Others look for unsafe settings in [the files that build and deploy](rules.md#files-that-build-and-deploy) a project: GitHub Actions workflows, Dockerfiles, Kubernetes manifests and Terraform. [The rules](rules.md) name them.

Shell means scripts for `sh` and Bash. A file without an extension counts if its first line names `sh`, `bash` or `dash`. Scripts for other shells and templates such as `.sh.tpl` keep their layout.

Luau means `.luau` files, and Lua means `.lua` files, which may hold either language. Rules that depend on what Roblox or Luau provides, such as `undefined-name`, only cover `.luau` files.

Dockerfile means `Dockerfile` and `Containerfile`, also with something after a dot, as in `Dockerfile.dev`, and files that end in `.dockerfile`. Terraform means `.tf`, `.tfvars` and `.tftest.hcl` files. HCL is every other `.hcl` file, such as `docker-bake.hcl`. A `docker-bake.json` is JSON, and a Compose file is YAML. xfmt never changes `.terraform.lock.hcl`, which Terraform writes.

## Files it can't format

xfmt reads its own result back and compares it with the original before it writes a file. If the two could mean something else, or it can't read the file at all, it leaves the layout alone, still lints the file, and says why:

```text
config.yaml:12:3 format: Left unformatted because ...
```

Templates that aren't valid until something renders them, such as Helm charts, are left alone without a message.
