const common = require("./component_meaning_common.cjs");

const { BLOCKS, SPACE, code } = common;
const EXACT = new Set(["pre", "textarea"]);
const isText = (node) => node?.type === "Text";
const isBlank = (node) => isText(node) && /^[ \t\r\n\f]*$/.test(node.data);

/** Whether space around a node never shows. */
function isBlock(node, names) {
  if (node?.type !== "RegularElement" || !BLOCKS.has(node.name) || names.inline.has(node.name)) {
    return false;
  }
  const text = JSON.stringify(code(node.attributes));
  const words = text.match(/[\w-]+/g) ?? [];
  return !common.isInline(text) && !words.some((word) => names.inline.has(word));
}

/** The attributes that decide whether the space in an element shows. */
function spaceOf(element, outer, names) {
  if (EXACT.has(element.name)) {
    return "exact";
  }
  const text = JSON.stringify(code(element.attributes ?? []));
  const words = new Set(text.match(/[\w-]+/g));
  const isStyled = common.keepsSpace(text) || names.kept.has(element.name);
  return isStyled || words.values().some((word) => names.kept.has(word)) ? "styled" : outer;
}

/** Applies the compiler's own rules about space to the nodes in an element or block. */
function children(fragment, space, names) {
  let nodes = fragment.nodes;
  if (space !== "exact") {
    const first = nodes.findIndex((node) => !isBlank(node) && node.type !== "Comment");
    const last = nodes.findLastIndex((node) => !isBlank(node) && node.type !== "Comment");
    nodes = nodes
      .map((node, index) => {
        if (!isText(node)) {
          return node;
        }
        const [previous, next] = [nodes[index - 1], nodes[index + 1]];
        let data = node.data;
        if (index <= first || isBlock(previous, names)) {
          data = data.replace(/^[ \t\r\n]+/, "");
        }
        if (index >= last || isBlock(next, names)) {
          data = data.replace(/[ \t\r\n]+$/, "");
        }
        if (previous?.type !== "ExpressionTag") {
          data = data.replace(/^[ \t\r\n]+/, " ");
        }
        if (next?.type !== "ExpressionTag") {
          data = data.replace(/[ \t\r\n]+$/, " ");
        }
        return { type: "Text", data: space === "joined" ? data.replace(SPACE, " ") : data };
      })
      .filter((node) => !isText(node) || node.data !== "");
  }
  return nodes.map((node) => tidy(node, space, names));
}

function attribute(node, element) {
  if (node.type === "StyleDirective" && node.value === true) {
    const expression = { type: "Identifier", name: node.name };
    return code({ ...node, value: { type: "ExpressionTag", expression } });
  }
  if (!Array.isArray(node.value)) {
    return code(node);
  }
  const [only] = node.value;
  if (node.value.length === 1 && only.type === "ExpressionTag") {
    return code({ ...node, value: only });
  }
  const isClass = node.name === "class" && element.type === "RegularElement";
  const value = node.value.map((part, index) => {
    const isLast = index === node.value.length - 1;
    return isText(part)
      ? { type: "Text", data: isClass ? classes(part.data, isLast) : part.data }
      : part;
  });
  return code({ ...node, value });
}

const classes = (text, isLast) =>
  isLast ? text.replace(SPACE, " ").trimEnd() : text.replace(SPACE, " ");

function tidy(node, space, names) {
  if (!node || typeof node !== "object") {
    return node;
  }
  if (isText(node) || node.type === "Comment") {
    return { type: node.type, data: node.data };
  }
  const inner = node.attributes ? spaceOf(node, space, names) : space;
  const parts = Object.entries(code(node)).map(([key, value]) => {
    if (key === "attributes") {
      return [key, node.attributes.map((item) => attribute(item, node))];
    }
    if (node[key]?.type === "Fragment") {
      return [key, children(node[key], inner, names)];
    }
    return [key, value];
  });
  return Object.fromEntries(parts);
}

function views(source, load) {
  const root = load("svelte/compiler").parse(source, { modern: true });
  const css = root.css?.content.styles ?? "";
  const script = (part) =>
    part && { code: code(part.content), attributes: part.attributes.map((x) => attribute(x, x)) };
  const html = [];
  const visit = (node) => {
    for (const value of Object.values(node ?? {})) {
      if (value?.type === "Comment" && typeof value.data === "string") {
        html.push(value.data);
      }
      if (value && typeof value === "object") {
        visit(value);
      }
    }
  };
  visit(root.fragment);
  return {
    module: script(root.module),
    instance: script(root.instance),
    options: root.options?.attributes.map((item) => attribute(item, item)),
    css: common.sheet(css),
    comments: html,
    codeComments: (root.comments ?? []).map((item) => common.comment(item.value)),
    markup: children(root.fragment, "joined", {
      inline: common.inlineNames(css),
      kept: common.keptNames(css),
    }),
  };
}

function outputs(source, load) {
  const options = { generate: "server", cssHash: () => "hash", filename: "a.svelte" };
  options.experimental = { async: true };
  const { js } = load("svelte/compiler").compile(source, options);
  const parsed = load("acorn").parse(js.code, { ecmaVersion: "latest", sourceType: "module" });
  const injected = (text) => (/\.hash\b[^<]*\{/.test(text) ? common.sheet(text) : text);
  const tree = common.mapStrings(code(parsed), injected);
  return [
    tree,
    common.mapStrings(tree, common.joinSpace),
    common.mapStrings(tree, common.dropSpaceAtBlocks),
  ];
}

module.exports = { outputs, views };
