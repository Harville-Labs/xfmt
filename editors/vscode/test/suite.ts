import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import {
  ConfigurationTarget,
  commands,
  type Diagnostic,
  type Disposable,
  extensions,
  languages,
  Uri,
  window,
  workspace,
} from "vscode";

function open(name: string) {
  const folder = workspace.workspaceFolders?.[0];
  assert(folder);
  return Uri.joinPath(folder.uri, name);
}

/** Waits until the diagnostics of a file have these rules. */
async function finds(uri: Uri, rules: string[]): Promise<Diagnostic[]> {
  let listener: Disposable | undefined;
  try {
    return await new Promise((resolve, reject) => {
      const look = () => {
        const found = languages.getDiagnostics(uri).filter(({ source }) => source === "xfmt");
        if (found.map(({ code }) => code).join() === rules.join()) {
          resolve(found);
        }
      };
      listener = languages.onDidChangeDiagnostics(look);
      setTimeout(() => reject(new Error(`${uri} never had ${rules}`)), 20_000);
      look();
    });
  } finally {
    listener?.dispose();
  }
}

export async function run(): Promise<void> {
  const extension = extensions.getExtension("harville-labs.xfmt");
  assert(extension);
  await extension.activate();

  const python = open("a.py");
  const editor = await window.showTextDocument(await workspace.openTextDocument(python));
  const [comment] = await finds(python, ["comment"]);
  assert.equal(comment?.range.start.character, 9);
  await editor.document.save();
  await editor.edit((edit) => edit.insert(editor.document.positionAt(0), "breakpoint( )\n"));
  await finds(python, ["debug", "comment"]);
  await editor.document.save();
  assert.equal(await readFile(python.fsPath, "utf8"), "breakpoint()\nx = 1  # why\n");

  const windows = open("crlf.py");
  await window.showTextDocument(await workspace.openTextDocument(windows));
  await commands.executeCommand("editor.action.formatDocument");
  await workspace.save(windows);
  assert.equal(await readFile(windows.fsPath, "utf8"), "x = 1\ny = 2\n");

  const settings = open("xfmt.toml");
  const toml = await window.showTextDocument(await workspace.openTextDocument(settings));
  await toml.edit((edit) => edit.insert(toml.document.positionAt(0), "exclud = []\n"));
  await finds(settings, ["configuration"]);
  await toml.document.save();
  await finds(python, []);
  await toml.edit((edit) => edit.replace(toml.document.lineAt(0).range, 'exclude = ["b.py"]'));
  await toml.document.save();
  await finds(python, ["debug", "comment"]);

  const path = workspace.getConfiguration("xfmt");
  const working = path.get("path");
  await path.update("path", "/missing/xfmt", ConfigurationTarget.Global);
  await finds(python, []);
  await path.update("path", working, ConfigurationTarget.Global);
  await finds(python, ["debug", "comment"]);
}
