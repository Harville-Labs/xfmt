const fs = require("node:fs");
const path = require("node:path");
const load = (name) => require(path.resolve(process.argv[2], name));
const jsonc = load("jsonc-parser");
const json5 = load("json5");

const Kind = { comments: new Set([12, 13]), space: new Set([14, 15]), comma: 5, end: 17 };
const CLOSERS = new Set([2, 4]);

/** Lists every token as it is written, without commas that end a list, and every comment. */
function read(text) {
  const scanner = jsonc.createScanner(text, false);
  const tokens = [];
  const comments = [];
  let waiting = [];
  let hasComma = false;
  for (let kind = scanner.scan(); kind !== Kind.end; kind = scanner.scan()) {
    const value = text.slice(
      scanner.getTokenOffset(),
      scanner.getTokenOffset() + scanner.getTokenLength(),
    );
    if (Kind.space.has(kind)) {
      continue;
    }
    if (Kind.comments.has(kind)) {
      const lines = value.split("\n").map((line) => line.trim());
      waiting.push([lines.join("\n"), tokens.at(-1) ?? ""]);
    } else if (kind === Kind.comma) {
      hasComma = true;
    } else {
      if (hasComma && !CLOSERS.has(kind)) {
        tokens.push(",");
      }
      hasComma = false;
      tokens.push(value);
      comments.push(...waiting.map((comment) => [...comment, value]));
      waiting = [];
    }
  }
  comments.push(...waiting);
  return { tokens: tokens.join("\n"), comments: JSON.stringify(comments), texts: texts(comments) };
}

function texts(comments) {
  return JSON.stringify(comments.map(([text]) => text));
}

function values(file, text) {
  if (file.endsWith(".json5")) {
    return json5.stringify(json5.parse(text));
  }
  const errors = [];
  const options = { allowTrailingComma: true, allowEmptyContent: true };
  const tree = jsonc.parseTree(text, errors, options);
  if (errors.length > 0) {
    throw new Error("not JSON");
  }
  const parts = [];
  const visit = (node) => {
    if (node === undefined) {
      return;
    }
    parts.push(node.type);
    if (node.children === undefined) {
      parts.push(
        typeof node.value === "number" ? text.substr(node.offset, node.length) : node.value,
      );
    }
    for (const child of node.children ?? []) {
      visit(child);
    }
    parts.push("end");
  };
  visit(tree);
  return JSON.stringify(parts);
}

function compare(file, before, after) {
  let expected;
  try {
    expected = values(file, before);
  } catch {
    return "unparseable";
  }
  try {
    if (values(file, after) !== expected) {
      return "meaning changed";
    }
  } catch {
    return "meaning changed";
  }
  const [old, now] = [read(before), read(after)];
  if (old.tokens !== now.tokens) {
    return "meaning changed";
  }
  if (old.comments === now.comments) {
    return "same";
  }
  return old.texts === now.texts ? "comments moved" : "comments lost";
}

for (const line of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
  const [file, ...paths] = line.split("\t");
  const [before, after] = paths.map((name) =>
    fs
      .readFileSync(name, "utf8")
      .replaceAll("\r\n", "\n")
      .replace(/^\ufeff/, ""),
  );
  console.log(`${compare(file, before, after)}\t${file}`);
}
