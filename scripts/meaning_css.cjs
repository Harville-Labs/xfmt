const fs = require("node:fs");
const path = require("node:path");

const modules = path.resolve(process.argv[2]);
const lightning = require(path.join(modules, "lightningcss"));
const esbuild = require(path.join(modules, "esbuild"));
const postcss = require(path.join(modules, "postcss"));

const EXACT = /(\\[^]|"(?:[^"\\]|\\[^])*"|'(?:[^'\\]|\\[^])*')/;
const DECIMAL = /(?<![\w.-])([-+]?)(\d*)\.(\d+)/g;
const PRODUCT = /\s*(\/|\*(?=\s*(?:[\w(]|[.-]\d)))\s*/g;

/** Evens out what has no meaning: spaces next to symbols, the case of colors, and `0` digits. */
function plain(code) {
  const parts = code.split(EXACT).map((part, index, all) => {
    const isString = (text) => text !== undefined && !text.startsWith("\\");
    if (index % 2 === 1) return part.startsWith("\\") ? part : JSON.stringify(part.slice(1, -1));
    if (part.trim() === "" && isString(all[index - 1]) && isString(all[index + 1])) return " ";
    return part
      .replace(/#[0-9a-fA-F]{3,8}\b/g, (color) => color.toLowerCase())
      .replace(DECIMAL, (_, sign, whole, rest) => {
        const digits = rest.replace(/0+$/, "");
        return `${sign}${whole.replace(/^0+(?=\d)/, "") || "0"}${digits && "."}${digits}`;
      })
      .replace(/:[A-Z-]+\b/g, (name) => name.toLowerCase())
      .replace(/\s*\+\s*(?=[*#:&[]|\.[a-z_-])/gi, "+")
      .replace(PRODUCT, "$1")
      .replace(/=([\w-]+)(?=\]| i\])/g, '="$1"')
      .replace(/([,:;{}(<>=~])\s+/g, "$1")
      .replace(/\s+([,;{})<>=!~])/g, "$1")
      .replace(/;}/g, "}")
      .replace(/\)(?=[\w#-])/g, ") ")
      .replace(/^(?=[\w#-])/, isString(all[index - 1]) ? " " : "")
      .replace(/(?<=[\w)])$/, isString(all[index + 1]) ? " " : "");
  });
  return parts.join("");
}

function attempt(read) {
  try {
    return read();
  } catch {
    return null;
  }
}

function minifyWithLightning(code, errorRecovery) {
  const filename = "a.css";
  const options = { filename, code: Buffer.from(code), minify: true, errorRecovery };
  return attempt(() => plain(lightning.transform(options).code.toString()));
}

function minifyWithEsbuild(code) {
  const options = { loader: "css", minify: true, legalComments: "none", logLevel: "silent" };
  return attempt(() => plain(esbuild.transformSync(code, options).code));
}

function outline(code) {
  return attempt(() => {
    const nodes = [];
    postcss.parse(code).walk((node) => {
      if (node.type === "comment") nodes.push(node.source.input.css.slice(...range(node)));
      else if (node.type === "decl") nodes.push(`${node.prop.toLowerCase()}:${node.important}`);
      else nodes.push(`${node.type} ${node.name ?? ""} ${(node.nodes ?? []).length}`.toLowerCase());
    });
    return nodes.join("\n");
  });
}

function range(node) {
  return [node.source.start.offset, node.source.end.offset];
}

function compare(before, after) {
  const checks = {
    lightning: (code) => minifyWithLightning(code, false) ?? minifyWithLightning(code, true),
    esbuild: minifyWithEsbuild,
    postcss: outline,
  };
  let parsed = 0;
  for (const [name, check] of Object.entries(checks)) {
    const old = check(before);
    const found = check(after);
    if (old !== found) return `meaning changed (${name})`;
    parsed += old === null ? 0 : 1;
  }
  return parsed === 0 ? "unparseable" : "same";
}

const lines = fs.readFileSync(0, "utf8").split("\n").filter(Boolean);
for (const line of lines) {
  const [name, before, after] = line.split("\t");
  const read = (file) => fs.readFileSync(file, "utf8").replaceAll("\r\n", "\n");
  console.log(`${compare(read(before), read(after))}\t${name}`);
}
