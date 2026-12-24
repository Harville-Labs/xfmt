/**
 * Formats components with Prettier.
 * Usage: node component.cjs NODE_MODULES < rows of `name\tinput\toutput\tshipped|adjusted`
 */
const fs = require("node:fs");
const Module = require("node:module");
const path = require("node:path");

const [modules] = process.argv.slice(2);
const load = (name) => require(path.resolve(modules, name));
/** What xfmt does on purpose, as changes to prettier-plugin-svelte. Each must still apply. */
const DIFFERENCES = [
  [
    "return fill(splitTextToDocs(node));",
    `{
      const text = getUnencodedText(node);
      const words = join(line, text.split(/[\\t\\n\\f\\r ]+/));
      const starts = startsWithLinebreak(text, 2) ? 2 : Number(startsWithLinebreak(text));
      const ends = endsWithLinebreak(text, 2) ? 2 : Number(endsWithLinebreak(text));
      return [
        ...Array(starts).fill(hardline),
        fill(words.slice(starts ? 2 : 0, ends ? -2 : undefined)),
        ...Array(ends).fill(hardline),
      ];
    }`,
  ],
  ["isInlineElement(path, options, childNode)", "isInlineChild(childNode)"],
  ["isInlineElement(path, options, prevNode)", "isInlineChild(prevNode)"],
  ["isInlineElement(path, options, nextNode)", "isInlineChild(nextNode)"],
  [
    "function printChildren(path, print, options) {",
    `const INLINE = new Set(["Component", "ExpressionTag", "HtmlTag", "RenderTag", "SlotElement",
      "SvelteComponent", "SvelteElement", "SvelteSelf"]);
    function printChildren(path, print, options) {
      const isInlineChild = (node) =>
        isInlineElement(path, options, node) || INLINE.has(node?.type);`,
  ],
];

function adjustedPlugin() {
  const file = path.resolve(modules, "prettier-plugin-svelte/plugin.js");
  let code = fs.readFileSync(file, "utf8");
  for (const [before, after] of DIFFERENCES) {
    if (!code.includes(before)) {
      throw new Error(`prettier-plugin-svelte no longer has: ${before}`);
    }
    code = code.replace(before, () => after);
  }
  const plugin = new Module(file, module);
  plugin.filename = file;
  plugin.paths = Module._nodeModulePaths(path.dirname(file));
  plugin._compile(code, file);
  return plugin.exports;
}

/** The order that the parts of a component already have, or the default if they are mixed. */
function sortOrder(source) {
  const root = load("svelte/compiler").parse(source, { modern: true });
  const isMarkup = (node) => node.type !== "Text" || node.data.trim() !== "";
  const places = [
    ["options", root.options],
    ["scripts", root.module],
    ["scripts", root.instance],
    ["styles", root.css],
    ...root.fragment.nodes
      .filter((node) => isMarkup(node) && node.type !== "Comment")
      .map((node) => ["markup", node]),
  ].filter(([, node]) => node);
  places.sort(([, left], [, right]) => left.start - right.start);
  const order = places.map(([name]) => name).filter((name, at, all) => name !== all[at - 1]);
  if (new Set(order).size < order.length) {
    return "options-scripts-markup-styles";
  }
  const missing = ["options", "scripts", "markup", "styles"].filter((x) => !order.includes(x));
  return [...missing, ...order].join("-");
}

const plugins = {};

async function format(file, target, kind) {
  const source = fs.readFileSync(file, "utf8");
  const options = {
    filepath: file,
    printWidth: 100,
    svelteIndentScriptAndStyle: false,
    plugins: [],
    endOfLine: "lf",
  };
  if (file.endsWith(".svelte")) {
    plugins.shipped ??= load("prettier-plugin-svelte");
    plugins.adjusted ??= adjustedPlugin();
    options.plugins = [plugins[kind]];
    if (kind === "adjusted") {
      options.svelteSortOrder = sortOrder(source);
    }
  }
  fs.writeFileSync(target, await load("prettier").format(source, options));
}

async function main() {
  for (const line of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
    const [name, input, output, kind] = line.split("\t");
    let status = "ok";
    try {
      await format(input, output, kind);
    } catch (error) {
      status = `failed: ${String(error.message).split("\n")[0].replaceAll("\t", " ")}`;
    }
    console.log(`${status}\t${name}`);
  }
}

main();
