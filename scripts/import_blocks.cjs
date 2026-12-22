// Prints the runs of imports in each file that is listed on standard input, as JSON.
// Usage: node import_blocks.cjs NODE_MODULES < FILES
const fs = require("node:fs");
const path = require("node:path");
const ts = require(path.resolve(process.argv[2], "typescript"));

const SCRIPT = /<script(?:"[^"]*"|'[^']*'|[^>"'])*>([\s\S]*?)<\/script>/g;
// Biome leaves scripts of this type as they are.
const UNREAD = '<script type="text/babel"';

function blocksOf(text, isJsx) {
  const kind = isJsx ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const source = ts.createSourceFile("a", text, ts.ScriptTarget.Latest, false, kind);
  if (source.parseDiagnostics.length > 0) {
    return null;
  }
  const blocks = [];
  let run = null;
  for (const statement of source.statements) {
    if (ts.isImportDeclaration(statement)) {
      const comments = ts.getTrailingCommentRanges(text, statement.end) ?? [];
      const end = comments.at(-1)?.end ?? statement.end;
      run = { start: run ? run.start : statement.pos, end };
      continue;
    }
    if (run) {
      blocks.push(run);
    }
    run = null;
  }
  if (run) {
    blocks.push(run);
  }
  return blocks.map(({ start, end }) => text.slice(start, end).trim().replaceAll(/\n +/g, "\n"));
}

for (const file of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
  const text = fs.readFileSync(file, "utf8");
  const suffix = path.extname(file);
  const isComponent = suffix === ".vue" || suffix === ".svelte";
  const read = [...text.matchAll(SCRIPT)].filter((match) => !match[0].startsWith(UNREAD));
  const scripts = isComponent ? read.map((match) => match[1]) : [text];
  const isJsx = !isComponent && !/\.[mc]?ts$/.test(suffix);
  const blocks = scripts.map((script) => blocksOf(script, isJsx));
  console.log(JSON.stringify([file, blocks.includes(null) ? null : blocks.flat()]));
}
