import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const [program = "code", xfmt = "xfmt"] = Bun.argv.slice(2);
const extension = resolve(import.meta.dir, "..");
const folder = await mkdtemp(join(tmpdir(), "xfmt-vscode-"));
const suite = join(folder, "suite.cjs");
await Bun.build({
  entrypoints: [join(import.meta.dir, "suite.ts")],
  target: "node",
  format: "cjs",
  external: ["vscode"],
}).then((built) => Bun.write(suite, built.outputs[0] ?? ""));

const files = {
  "work/.git/HEAD": "",
  "work/a.py": "x  =  1  # why\n",
  "work/crlf.py": "x  =  1\r\ny = 2\r\n",
  "work/xfmt.toml": "",
  "data/User/settings.json": JSON.stringify({
    "xfmt.path": resolve(xfmt),
    "editor.formatOnSave": true,
    "editor.defaultFormatter": "harville-labs.xfmt",
    "telemetry.telemetryLevel": "off",
    "update.mode": "none",
  }),
};
for (const [name, text] of Object.entries(files)) {
  await Bun.write(join(folder, name), text);
}
const editor = Bun.spawn(
  [
    program,
    join(folder, "work"),
    `--extensionDevelopmentPath=${extension}`,
    `--extensionTestsPath=${suite}`,
    `--user-data-dir=${join(folder, "data")}`,
    `--extensions-dir=${join(folder, "extensions")}`,
    "--disable-workspace-trust",
    "--skip-welcome",
    "--skip-release-notes",
    "--use-inmemory-secretstorage",
  ],
  { stdio: ["ignore", "inherit", "inherit"], timeout: 120_000 },
);
const code = await editor.exited;
await rm(folder, { recursive: true, force: true });
process.exit(code);
