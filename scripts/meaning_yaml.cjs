const fs = require("node:fs");
const path = require("node:path");
const util = require("node:util");
const yaml = require(path.resolve(process.argv[2], "js-yaml"));

const EVERYTHING = {
  breakLength: Number.POSITIVE_INFINITY,
  depth: null,
  maxArrayLength: null,
  maxStringLength: null,
};

function load(file) {
  try {
    return util.inspect(yaml.loadAll(fs.readFileSync(file, "utf8")), EVERYTHING);
  } catch {
    return null;
  }
}

for (const line of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
  const [name, before, after] = line.split("\t");
  const old = load(before);
  console.log(`${old === null || old === load(after) ? "same" : "js-yaml differs"}\t${name}`);
}
