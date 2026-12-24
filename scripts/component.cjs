const fs = require("node:fs");
const Module = require("node:module");
const path = require("node:path");

const [modules, action] = process.argv.slice(2);
const load = (name) => require(path.resolve(modules, name));
const EXTENSIONS = { "": "js", js: "js", jsx: "jsx", ts: "ts", typescript: "ts", tsx: "tsx" };
const SCRIPT_TYPES = new Set(["module", "text/javascript", "application/javascript", "text/babel"]);

function extension({ lang, type, src }) {
  if (src !== undefined) {
    return "other";
  }
  if (lang === undefined && type !== undefined) {
    return SCRIPT_TYPES.has(type) ? "js" : "other";
  }
  return EXTENSIONS[lang ?? ""] ?? "other";
}

function svelteScripts(source) {
  const root = load("svelte/compiler").parse(source, { modern: true });
  return ["module", "instance"].flatMap((name) => {
    const script = root[name];
    if (!script) {
      return [];
    }
    const text = (attribute) => (attribute.value === true ? "" : attribute.value[0].data);
    const attributes = script.attributes.map((attribute) => [attribute.name, text(attribute)]);
    const { start, end } = script.content;
    return [{ name, start, end, extension: extension(Object.fromEntries(attributes)) }];
  });
}

function vueScripts(source) {
  const options = { sourceMap: false, ignoreEmpty: false };
  const { descriptor, errors } = load("@vue/compiler-sfc").parse(source, options);
  if (errors.length > 0) {
    throw errors[0];
  }
  return ["script", "scriptSetup"].flatMap((name) => {
    const block = descriptor[name];
    if (!block) {
      return [];
    }
    const { start, end } = block.loc;
    return [{ name, start: start.offset, end: end.offset, extension: extension(block.attrs) }];
  });
}

/** Writes each script of a component, and all the text around them, to files of their own. */
function split(file, folder) {
  const source = fs.readFileSync(file, "utf8");
  const read = file.endsWith(".vue") ? vueScripts : svelteScripts;
  const scripts = read(source).sort((left, right) => left.start - right.start);
  fs.mkdirSync(folder, { recursive: true });
  let copied = 0;
  let outside = "";
  for (const { name, start, end, extension } of scripts) {
    outside += `${source.slice(copied, start)}\0${name}\0`;
    fs.writeFileSync(path.join(folder, `${name}.${extension}`), source.slice(start, end));
    copied = end;
  }
  fs.writeFileSync(path.join(folder, "outside"), outside + source.slice(copied));
}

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
  const run = { split, format }[action];
  for (const line of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
    const [name, input, output, kind] = line.split("\t");
    let status = "ok";
    try {
      await run(input, output, kind);
    } catch (error) {
      status = `failed: ${String(error.message).split("\n")[0].replaceAll("\t", " ")}`;
    }
    console.log(`${status}\t${name}`);
  }
}

main();
