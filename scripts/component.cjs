const fs = require("node:fs");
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

async function format(file, target) {
  const plugins = file.endsWith(".svelte") ? [load("prettier-plugin-svelte")] : [];
  const options = {
    filepath: file,
    printWidth: 100,
    svelteIndentScriptAndStyle: false,
    plugins,
    endOfLine: "lf",
  };
  fs.writeFileSync(target, await load("prettier").format(fs.readFileSync(file, "utf8"), options));
}

async function main() {
  const run = { split, format }[action];
  for (const line of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
    const [name, input, output] = line.split("\t");
    let status = "ok";
    try {
      await run(input, output);
    } catch (error) {
      status = `failed: ${String(error.message).split("\n")[0].replaceAll("\t", " ")}`;
    }
    console.log(`${status}\t${name}`);
  }
}

main();
