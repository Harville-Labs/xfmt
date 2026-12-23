const fs = require("node:fs");
const path = require("node:path");
const [typescript, bundler, before, after, ...files] = process.argv.slice(2);
const ts = require(path.resolve(typescript, "typescript"));
const esbuild = require(path.resolve(bundler, "esbuild"));

const SCRIPT = /(<script(?:"[^"]*"|'[^']*'|[^>"'])*>)([\s\S]*?)(<\/script>)/g;

function parse(text) {
  return ts.createSourceFile("a.jsx", text, ts.ScriptTarget.Latest, false, ts.ScriptKind.JSX);
}

function compile(text, loader, keepsUnused) {
  const compilerOptions = { verbatimModuleSyntax: keepsUnused, jsx: "preserve" };
  const options = { loader, jsx: "preserve", logLevel: "silent", legalComments: "none" };
  options.minifyWhitespace = true;
  const { code, warnings } = esbuild.transformSync(text, {
    ...options,
    tsconfigRaw: { compilerOptions },
  });
  return { code, warnings: warnings.map((warning) => warning.text).sort() };
}

function compileScript(text) {
  try {
    return compile(text, "ts", true);
  } catch {
    return compile(text, "tsx", true);
  }
}

function bindingsOf(statement) {
  const from = statement.moduleSpecifier.text;
  const clause = statement.importClause;
  const attributes = (statement.attributes?.elements ?? []).map(
    (element) => `${element.name.text}=${element.value.text}`,
  );
  const names = [];
  if (clause?.name) {
    names.push([clause.name.text, "default"]);
  }
  if (clause?.namedBindings?.elements) {
    for (const element of clause.namedBindings.elements) {
      names.push([element.name.text, (element.propertyName ?? element.name).text]);
    }
  } else if (clause?.namedBindings) {
    names.push([clause.namedBindings.name.text, "*"]);
  }
  const source = [from, ...attributes].join(" ");
  return { source, names: names.map(([local, name]) => [local, `${name} of ${source}`]) };
}

/** Drops every caught error that its block never mentions, by the syntax tree. */
function withoutUnusedErrors(code, statement) {
  const mentions = (node, name) => {
    if (ts.isPropertyAccessExpression(node)) {
      return mentions(node.expression, name);
    }
    const isName = ts.isIdentifier(node) && node.text === name;
    return isName || ts.forEachChild(node, (child) => mentions(child, name)) === true;
  };
  const unused = [];
  const visit = (node) => {
    const error = ts.isCatchClause(node) && node.variableDeclaration?.name;
    if (error && ts.isIdentifier(error) && !mentions(node.block, error.text)) {
      unused.push([error.pos, error.end]);
    }
    ts.forEachChild(node, visit);
  };
  visit(statement);
  let text = "";
  let at = statement.pos;
  for (const [start, end] of unused.sort(([left], [right]) => left - right)) {
    text += code.slice(at, start).replace(/\($/, "");
    at = end + 1;
  }
  return text + code.slice(at, statement.end);
}

function read(code) {
  const source = parse(code);
  const parts = [];
  const words = new Set();
  let run = null;
  for (const statement of source.statements) {
    const isImport = ts.isImportDeclaration(statement);
    if (isImport && statement.importClause) {
      const { source: from, names } = bindingsOf(statement);
      run ??= { sources: new Set(), names: new Map() };
      run.sources.add(from);
      for (const [local, name] of names) {
        run.names.set(local, name);
      }
      continue;
    }
    if (run) {
      parts.push(run);
      run = null;
    }
    const text = withoutUnusedErrors(code, statement).trim();
    parts.push(text.replaceAll(/\blet\b/g, "const"));
    for (const [word] of text.matchAll(/[\w$]+/g)) {
      words.add(word);
    }
  }
  if (run) {
    parts.push(run);
  }
  return { parts, words };
}

function differenceOf(old, fixed, markup) {
  const [left, right] = [read(old.code), read(fixed.code)];
  if (left.parts.length !== right.parts.length) {
    return "the statements";
  }
  for (const [index, part] of left.parts.entries()) {
    const other = right.parts[index];
    if (typeof part === "string" || typeof other === "string") {
      if (part !== other) {
        return `the statement ${String(part).slice(0, 200)}`;
      }
      continue;
    }
    if ([...part.sources].sort().join() !== [...other.sources].sort().join()) {
      return "the modules that are loaded";
    }
    for (const [local, name] of other.names) {
      if (part.names.get(local) !== name) {
        return `the import of ${local}`;
      }
    }
    for (const local of part.names.keys()) {
      const isUsed = left.words.has(local) || markup.includes(local);
      if (!other.names.has(local) && isUsed) {
        return `the import of ${local}, which is used`;
      }
    }
  }
  const news = fixed.warnings.filter((warning) => !old.warnings.includes(warning));
  return news.length > 0 ? `a new warning: ${news[0]}` : null;
}

function compareScripts(old, fixed) {
  const [left, right] = [old, fixed].map((text) => [...text.matchAll(SCRIPT)]);
  const [outside, stillOutside] = [old, fixed].map((text) => text.replaceAll(SCRIPT, "$1$3"));
  if (outside !== stillOutside || left.length !== right.length) {
    return "the markup";
  }
  for (const [index, script] of left.entries()) {
    const others = left.filter((_, at) => at !== index).map((other) => other[2]);
    const markup = [outside, ...others].join("\n");
    const codes = [script, right[index]].map((match) => compileScript(match[2]));
    const difference = differenceOf(...codes, markup);
    if (difference) {
      return difference;
    }
  }
  return null;
}

function compare(file) {
  const [old, fixed] = [before, after].map((root) =>
    fs.readFileSync(path.join(root, file), "utf8"),
  );
  if (old === fixed) {
    return null;
  }
  const suffix = path.extname(file).replace(/^\.[mc]/, ".");
  if (suffix === ".vue" || suffix === ".svelte") {
    return compareScripts(old, fixed);
  }
  const loader = { ".ts": "ts", ".tsx": "tsx" }[suffix] ?? "jsx";
  return differenceOf(compile(old, loader, false), compile(fixed, loader, false), "");
}

for (const file of files) {
  let difference;
  try {
    difference = compare(file);
  } catch (error) {
    difference = `unreadable: ${String(error.message).replaceAll("\n", " ")}`;
  }
  console.log(JSON.stringify([file, difference]));
}
