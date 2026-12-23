/**
 * Writes what Tailwind and tw-animate-css know into `crates/xfmt_lint/src/design/tailwind.txt`.
 *
 *     cd FOLDER && npm install tailwindcss tw-animate-css
 *     node scripts/tailwind_classes.mjs FOLDER > crates/xfmt_lint/src/design/tailwind.txt
 *
 * It doesn't read how a utility is written. It gives Tailwind a theme with one made-up name for
 * each kind of value, and asks which classes made of those names it generates CSS for.
 */
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const folder = resolve(process.argv[2] ?? ".");
const require = createRequire(`${folder}/package.json`);
const library = dirname(require.resolve("tailwindcss/package.json"));
const animations = `${folder}/node_modules/tw-animate-css/dist/tw-animate.css`;
const { __unstable__loadDesignSystem } = await import(
  pathToFileURL(`${library}/dist/lib.mjs`).href
);

/** Bare values that a utility can take, by the letter that the table has for them. */
const BARE = [
  ["i", "7"],
  ["q", "7.25"],
  ["d", "7.3"],
  ["p", "7%"],
  ["p", "75%"],
  ["f", "7/9"],
];
const ARBITRARY = ["[3px]", "[red]", "[foo]", "[url(x)]", "[3]", "(--x)", "[1fr_2fr]", "['x']"];
const MADE_UP = /zz\d+zz/;
const MODIFIERS = ["50", "oklch"];
const CHILD_MARGIN = /:where\([^{]*>[^{]*\{[^}]*margin/s;

function load(css) {
  return __unstable__loadDesignSystem(css, {
    base: folder,
    async loadStylesheet(id) {
      const path = id === "tailwindcss" ? `${library}/index.css` : animations;
      return { path, base: dirname(path), content: readFileSync(path, "utf8") };
    },
  });
}

function known(system, classes) {
  const css = system.candidatesToCss(classes);
  return new Map(classes.map((name, at) => [name, css[at]]).filter(([, css]) => css));
}

/** The properties that a rule sets, without the variables that only pass a value on. */
function properties(css) {
  if (CHILD_MARGIN.test(css)) return ["gap"];
  const body = css.replace(/@property[^{]*\{[^}]*\}/g, "");
  const names = [...body.matchAll(/(?:^|[;{])\s*([\w-]+)\s*:/g)].map((match) => match[1]);
  const own = names.filter((name) => !name.startsWith("--"));
  return [...new Set(own.length ? own : names)].sort();
}

/** The starts of the theme variables that a utility can take its value from. */
function namespaces() {
  const own = readFileSync(`${library}/dist/lib.js`, "utf8").matchAll(/"--([a-z]+(?:-[a-z]+)*)"/g);
  const animated = readFileSync(animations, "utf8").matchAll(/--([a-z]+(?:-[a-z]+)*)-\*/g);
  const names = [...own, ...animated].map((match) => match[1]);
  return [...new Set(names)].filter((name) => !name.startsWith("tw-")).sort();
}

function groupBy(entries) {
  const groups = new Map();
  for (const [key, name] of entries) groups.set(key, [...(groups.get(key) ?? []), name]);
  return [...groups].sort(([left], [right]) => (left < right ? -1 : 1));
}

function describe(system, root, spaces) {
  const themed = spaces.map((space, at) => [space, `${root}-zz${at}zz`]);
  const bare = BARE.map(([letter, value]) => [letter, `${root}-${value}`]);
  const arbitrary = ARBITRARY.map((value) => ["a", `${root}-${value}`]);
  const all = [...themed, ...bare, ...arbitrary];
  const found = known(
    system,
    all.map(([, name]) => name),
  );
  const accepted = (list) => list.filter(([, name]) => found.has(name)).map(([key]) => key);
  const isBare = (name) => bare.some(([, other]) => other === name);
  const modifiers = (name) => MODIFIERS.filter((modifier) => modifier !== "50" || !isBare(name));
  const modified = [...found.keys(), root].flatMap((name) =>
    modifiers(name).map((modifier) => `${name}/${modifier}`),
  );
  const takesModifier = known(system, modified).size > 0;
  const letters = new Set([...accepted(bare), ...accepted(arbitrary)]);
  if (takesModifier) letters.add("m");
  return {
    letters: [...letters].join("") || "-",
    spaces: accepted(themed),
    properties: [...new Set([...found.values()].flatMap(properties))].sort(),
  };
}

function utilities(system, base, spaces) {
  const isNew = (kind) => {
    const old = new Set(base?.utilities.keys(kind));
    return system.utilities.keys(kind).filter((name) => !old.has(name));
  };
  const letters = (system, root) => describe(system, root, spaces).letters;
  const fresh = isNew("functional");
  const extended = (base ? system.utilities.keys("functional") : []).filter(
    (root) => !fresh.includes(root) && letters(system, root) !== letters(base, root),
  );
  const functional = [...fresh, ...extended];
  const lines = [];
  const plain = known(system, [...isNew("static"), ...functional]);
  const roots = functional.map((root) => [root, describe(system, root, spaces)]);
  const listed = system.getClassList().map(([name]) => name);
  for (const [root, { letters, spaces: own, properties: set }] of roots) {
    const values = listed
      .filter((name) => name.startsWith(`${root}-`) && !plain.has(name))
      .map((name) => name.slice(root.length + 1))
      .filter((value) => /^[a-z]/.test(value) && !MADE_UP.test(value))
      .filter((value) => !own.some((space) => system.theme.get([`--${space}-${value}`])));
    const isLonger = (value) =>
      functional.some(
        (other) => other.length > root.length && `${root}-${value}`.startsWith(`${other}-`),
      );
    const rest = values.filter((value) => !isLonger(value));
    const modified = rest.flatMap((value) => MODIFIERS.map((name) => `${root}-${value}/${name}`));
    const takesModifier = letters.includes("m") || known(system, modified).size > 0;
    const flags = takesModifier ? `${letters.replace("m", "")}m` : letters;
    lines.push(["root", root, flags, own.join(","), set.join(","), rest.join(" ")].join("\t"));
  }
  const groups = groupBy([...plain].map(([name, css]) => [properties(css).join(","), name]));
  return [...groups.map(([set, names]) => `plain\t${set}\t${names.join(" ")}`), ...lines];
}

function variants(system) {
  const lines = { plain: [], compound: [], any: [], number: [] };
  for (const { name, isArbitrary } of system.getVariants()) {
    if (name.startsWith("@") || name === "min" || name === "max") continue;
    if (system.theme.get([`--breakpoint-${name}`])) continue;
    const has = (value) => known(system, [`${name}-${value}:flex`]).size > 0;
    if (!isArbitrary) lines.plain.push(name);
    else if (has("foo")) lines.any.push(name);
    else if (has("hover")) lines.compound.push(name);
    else lines.number.push(name);
  }
  return Object.entries(lines).map(([kind, names]) => `variant\t${kind}\t${names.join(" ")}`);
}

const spaces = namespaces();
const names = spaces.map((space, at) => `--${space}-zz${at}zz: 1px;`).join("\n");
const probe = `@theme {\n${names}\n}`;
const plain = await load(`@import "tailwindcss";`);
const tailwind = await load(`@import "tailwindcss";\n${probe}`);
const animated = await load(`@import "tailwindcss";\n@import "tw-animate-css";\n${probe}`);
const { version } = require("tailwindcss/package.json");
const animate = JSON.parse(readFileSync(`${folder}/node_modules/tw-animate-css/package.json`));
const theme = [...plain.theme.entries()].map(([name]) => name.slice(2));
const added = [...animated.theme.entries()].map(([name]) => name.slice(2));
const isNew = (name) => !theme.includes(name) && !MADE_UP.test(name);
const output = [
  `package\ttailwindcss\t${version}`,
  `theme\t${theme.join(" ")}`,
  ...variants(plain),
  ...utilities(tailwind, undefined, spaces),
  `package\ttw-animate-css\t${animate.version}`,
  `theme\t${added.filter(isNew).join(" ")}`,
  ...utilities(animated, tailwind, spaces),
];
console.log(output.join("\n"));
