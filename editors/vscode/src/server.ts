import { execFile } from "node:child_process";
import { promisify } from "node:util";

export type Program =
  { kind: "ready" } | { kind: "missing" } | { kind: "unusable"; reason: string };

const run = promisify(execFile);

/** Finds out whether a program is an xfmt that can serve an editor. */
export async function probe(path: string): Promise<Program> {
  try {
    await run(path, ["--lsp", "--version"], { timeout: 10_000 });
    return { kind: "ready" };
  } catch (error) {
    if (error instanceof Error && "code" in error && error.code === "ENOENT") {
      return { kind: "missing" };
    }
    return { kind: "unusable", reason: error instanceof Error ? error.message : String(error) };
  }
}
