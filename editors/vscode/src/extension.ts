import {
  commands,
  EndOfLine,
  type ExtensionContext,
  env,
  type TextDocument,
  TextEdit,
  window,
  workspace,
} from "vscode";
import { LanguageClient } from "vscode-languageclient/node";
import { probe } from "./server.ts";

const INSTALL = "cargo install --git https://github.com/Harville-Labs/xfmt xfmt";

let client: LanguageClient | undefined;
let latest = Promise.resolve();

export function activate(context: ExtensionContext): Promise<void> {
  context.subscriptions.push(
    commands.registerCommand("xfmt.restart", restart),
    workspace.onDidChangeConfiguration((change) => {
      if (change.affectsConfiguration("xfmt.path")) {
        void restart();
      }
    }),
  );
  return restart();
}

export async function deactivate(): Promise<void> {
  await client?.stop();
}

function restart(): Promise<void> {
  latest = latest.then(start).catch((error: unknown) => {
    void window.showErrorMessage(`xfmt could not start. ${String(error)}`);
  });
  return latest;
}

async function start(): Promise<void> {
  const previous = client;
  client = undefined;
  await previous?.dispose();
  const command = workspace.getConfiguration("xfmt").get("path", "xfmt");
  const program = await probe(command);
  if (program.kind !== "ready") {
    const problem =
      program.kind === "missing"
        ? `xfmt was not found at \`${command}\`. Install it with \`${INSTALL}\`, or set \`xfmt.path\`.`
        : `This xfmt can't serve an editor. Update it with \`${INSTALL}\`. ${program.reason}`;
    void offerInstall(problem);
    return;
  }
  client = new LanguageClient(
    "xfmt",
    "xfmt",
    { command, args: ["--lsp"] },
    {
      documentSelector: [{ scheme: "file" }, { scheme: "untitled" }],
      middleware: {
        async provideDocumentFormattingEdits(document, options, token, next) {
          const edits = await next(document, options, token);
          return edits && withLineBreaks(document, edits);
        },
      },
    },
  );
  await client.start();
}

/** VS Code turns every line break in an edit into the document's own, so ask for a new kind. */
function withLineBreaks(document: TextDocument, edits: TextEdit[]): TextEdit[] {
  const replacesBreaks = edits.some(
    ({ range, newText }) => !range.isSingleLine && /(?<!\r)\n/.test(newText),
  );
  return document.eol === EndOfLine.CRLF && replacesBreaks
    ? [...edits, TextEdit.setEndOfLine(EndOfLine.LF)]
    : edits;
}

async function offerInstall(problem: string): Promise<void> {
  const copy = "Copy Install Command";
  const settings = "Open Settings";
  const choice = await window.showErrorMessage(problem, copy, settings);
  if (choice === copy) {
    await env.clipboard.writeText(INSTALL);
  } else if (choice === settings) {
    await commands.executeCommand("workbench.action.openSettings", "xfmt.path");
  }
}
