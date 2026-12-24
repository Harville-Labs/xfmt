const SPACE = /[ \t\r\n\f]+/g;
const PLACES = new Set([
  ...["start", "end", "loc", "range", "raw", "name_loc", "metadata", "extra", "errors"],
  ...["leadingComments", "trailingComments", "innerComments", "comments", "tokens"],
]);
const BLOCKS = new Set([
  ...["address", "article", "aside", "blockquote", "details", "dialog", "dd", "div", "dl", "dt"],
  ...["fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6"],
  ...["header", "hgroup", "hr", "li", "main", "menu", "nav", "ol", "p", "pre", "section", "table"],
  "ul",
]);

/** A tree of code without places, parentheses and empty statements. */
function code(node) {
  if (Array.isArray(node)) {
    return node.filter((item) => item?.type !== "EmptyStatement").map(code);
  }
  if (!node || typeof node !== "object") {
    return typeof node === "bigint" ? String(node) : node;
  }
  if (node instanceof RegExp) {
    return String(node);
  }
  if (node.type === "ParenthesizedExpression") {
    return code(node.expression);
  }
  if (node.type === "TSParenthesizedType") {
    return code(node.typeAnnotation);
  }
  const kept = Object.entries(node).filter(([key]) => !PLACES.has(key));
  const tidy = Object.fromEntries(kept.map(([key, value]) => [key, code(value)]));
  if (/^JSX(Element|Fragment)$/.test(node.type)) {
    tidy.children = jsxChildren(node.children);
  }
  const isPlainKey = node.key?.type === "StringLiteral" && !node.computed;
  if (isPlainKey && /^[A-Za-z_$][\w$]*$/.test(node.key.value)) {
    tidy.key = { type: "Identifier", name: node.key.value };
  }
  return tidy;
}

/** What React makes of the text and code in an element. */
function jsxChildren(children) {
  const found = [];
  for (const child of children) {
    const string = child.type === "JSXExpressionContainer" && child.expression.type;
    let item = code(child);
    if (child.type === "JSXText") {
      const lines = child.value.split("\n").map((line, index, all) => {
        const start = index > 0 ? line.trimStart() : line;
        return index < all.length - 1 ? start.trimEnd() : start;
      });
      item = lines.filter(Boolean).join(" ");
    } else if (string === "StringLiteral") {
      item = child.expression.value;
    }
    if (typeof item === "string" && typeof found.at(-1) === "string") {
      found.push(found.pop() + item);
    } else if (item !== "") {
      found.push(item);
    }
  }
  return found;
}

/** What a comment says, whatever its lines are indented by. */
const comment = (text) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .join("\n")
    .trim();

/** A style sheet without its layout. */
const sheet = (text) =>
  text
    .replace(/\/\*[\s\S]*?\*\//g, (found) => comment(found).replace(SPACE, ""))
    .replace(/["']/g, '"')
    .replace(/\s+|;(?=\s*\})/g, "")
    .toLowerCase();

const keepsSpace = (value) => /white-?space(-collapse)?(-|:\s*)(pre|break-spaces)/i.test(value);

const isInline = (text) => /(^|[\s:!"'`])(inline|contents)/.test(text);

/** The names that a style sheet puts in a line of text. */
function inlineNames(css) {
  const names = [];
  for (const [, selectors, body] of css.matchAll(/([^{}]*)\{([^{}]*)\}/g)) {
    if (/display:\s*(inline|contents)/.test(body)) {
      names.push(...selectors.matchAll(/[\w-]+/g).map(([name]) => name));
    }
  }
  return new Set(names);
}

/** The names that a style sheet gives a `white-space` which keeps it. */
function keptNames(css) {
  const names = [];
  for (const [, selectors, body] of css.matchAll(/([^{}]*)\{([^{}]*)\}/g)) {
    if (keepsSpace(body)) {
      names.push(...selectors.matchAll(/[\w-]+/g).map(([name]) => name));
    }
  }
  return new Set(names);
}

/** Applies `change` to every HTML string in generated code. */
function mapStrings(node, change) {
  if (Array.isArray(node)) {
    return node.map((item) => mapStrings(item, change));
  }
  if (typeof node === "string") {
    return change(node);
  }
  if (!node || typeof node !== "object") {
    return node;
  }
  const mapped = Object.entries(node).map(([key, value]) => [key, mapStrings(value, change)]);
  return Object.fromEntries(mapped);
}

const joinSpace = (text) => text.replace(SPACE, " ");
const dropSpaceAtBlocks = (html) =>
  joinSpace(html).replace(/ ?(<\/?([a-z][a-z0-9]*)\b[^<>]*>) ?/g, (all, tag, name) =>
    BLOCKS.has(name) ? tag : all,
  );

module.exports = {
  ...{ BLOCKS, SPACE, code, comment, dropSpaceAtBlocks, joinSpace, keepsSpace, keptNames },
  ...{ inlineNames, isInline, mapStrings, sheet },
};
