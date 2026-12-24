/**
 * Compares components before and after formatting with the real compilers.
 * Usage: node component_meaning.cjs NODE_MODULES < rows of `name\tbefore\tafter`
 */
const fs = require("node:fs");
const path = require("node:path");

const load = (name) => require(path.resolve(process.argv[2], name));
const svelte = require("./component_meaning_svelte.cjs");
const vue = require("./component_meaning_vue.cjs");

/** Returns where two trees first differ, or nothing. */
function difference(left, right, place = "") {
  if (left === right) {
    return undefined;
  }
  if (typeof left !== "object" || typeof right !== "object" || !left || !right) {
    return `${place}: ${JSON.stringify(left)} is now ${JSON.stringify(right)}`;
  }
  const keys = new Set([...Object.keys(left), ...Object.keys(right)]);
  for (const key of keys) {
    const found = difference(left[key], right[key], `${place}.${key}`);
    if (found) {
      return found;
    }
  }
  return undefined;
}

function meaning(before, after, isVue) {
  const { views, outputs } = isVue ? vue : svelte;
  let expected;
  try {
    expected = views(before, load);
  } catch {
    return "unparseable";
  }
  const actual = views(after, load);
  for (const [name, view] of Object.entries(expected)) {
    const found = difference(view, actual[name]);
    if (found) {
      return `changed ${name}${found}`;
    }
  }
  let wanted;
  try {
    wanted = outputs(before, load);
  } catch {
    return "same tree, but it does not compile";
  }
  const found = outputs(after, load);
  const level = wanted.findIndex((output, index) => !difference(output, found[index]));
  return (
    [
      "same output",
      "same output after joining space",
      "same output except for space next to blocks",
    ][level] ?? `changed output${difference(wanted.at(-1), found.at(-1))}`
  );
}

for (const line of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
  const [name, before, after] = line.split("\t");
  let result;
  try {
    const read = (file) => fs.readFileSync(file, "utf8").replaceAll("\r\n", "\n");
    result = meaning(read(before), read(after), name.endsWith(".vue"));
  } catch (error) {
    result = `broken: ${String(error.message).split("\n")[0]}`;
  }
  console.log(`${result.replaceAll("\t", " ").replaceAll("\n", " ").slice(0, 300)}\t${name}`);
}
