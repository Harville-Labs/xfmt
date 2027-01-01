# Editors

`xfmt --lsp` serves any editor that speaks the Language Server Protocol, over stdin and stdout. It needs no settings of its own.

A file gets the settings of its repository, [from the root and from its folders](configuration.md#one-file-or-one-per-folder). The result is what `xfmt .` gives there, with two differences:

- xfmt doesn't report a text that is only unformatted, because formatting it is one key away.
- It leaves out the rules that [compare files](rules.md#across-files). Run `xfmt .` for those.

A mistake in `xfmt.toml` is shown in that file, and nothing in its project is linted or formatted until you fix it. Changes to `xfmt.toml`, `.gitignore` and `.ignore` apply when you save a file, and right away in editors that watch files for the server.

## VS Code and Cursor

```sh
curl -fsSLO https://github.com/Harville-Labs/xfmt/releases/latest/download/xfmt-vscode.vsix
code --install-extension xfmt-vscode.vsix
```

To build it yourself, run `bun install --frozen-lockfile` and `bun run package` in `editors/vscode`.

Use `cursor` instead of `code` for Cursor. The extension's [README](https://github.com/Harville-Labs/xfmt/blob/main/editors/vscode/README.md) has the settings.

## Neovim

For version 0.11 or later, in `init.lua`:

```lua
vim.lsp.config("xfmt", {
  cmd = { "xfmt", "--lsp" },
  root_markers = { "xfmt.toml", ".git" },
})
vim.lsp.enable("xfmt")

vim.api.nvim_create_autocmd("BufWritePre", {
  callback = function(args)
    local formatting = { bufnr = args.buf, name = "xfmt", method = "textDocument/formatting" }
    if #vim.lsp.get_clients(formatting) > 0 then
      vim.lsp.buf.format({ bufnr = args.buf, name = "xfmt" })
    end
  end,
})
```

## Helix

In `languages.toml`, with one `[[language]]` for each language:

```toml
[language-server.xfmt]
command = "xfmt"
args = ["--lsp"]

[[language]]
name = "python"
auto-format = true
language-servers = [{ name = "xfmt" }, { name = "ty", except-features = ["format"] }]
```

List the other servers you want after it, since this list may replace the default one. This setup is untested.

## Zed

Zed's settings can change how it starts a server it knows, but its documentation shows no way to add a new one. xfmt would need a small Zed extension that runs `xfmt --lsp`, which doesn't exist yet.
