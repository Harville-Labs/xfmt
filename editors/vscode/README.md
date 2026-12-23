# xfmt for VS Code

Shows what [xfmt](https://github.com/Harville-Labs/xfmt) finds as you type and formats with it, with the same result as `xfmt ./path`.

[Install `xfmt`](https://github.com/Harville-Labs/xfmt#install) first. The extension doesn't contain it.

If VS Code can't find it, set `xfmt.path` to its full path.

To format on save, add this to your settings:

```json
{
  "editor.defaultFormatter": "harville-labs.xfmt",
  "editor.formatOnSave": true
}
```

Exceptions come from the repository's `xfmt.toml`. **xfmt: Restart** starts the server again, for example after you update `xfmt`.
