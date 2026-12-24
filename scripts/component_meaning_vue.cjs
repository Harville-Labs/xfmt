const common = require("./component_meaning_common.cjs");

const { BLOCKS, code } = common;
const [ELEMENT, TEXT, COMMENT] = [1, 2, 3];
/** Elements that ignore the space at both ends of their content, and maybe the space around them. */
const TABLES = ["caption", "col", "colgroup", "table", "tbody", "td", "tfoot", "th", "thead", "tr"];
const CLOSED = new Set([...BLOCKS, ...TABLES, "legend", "optgroup", "option", "summary"]);
const OPEN = ["audio", "button", "meter", "object", "progress", "select", "svg", "video"];
const HIDDEN = new Set(["datalist", "noscript", "template"]);
const DRAWN_TEXT = new Set(["a", "textPath", "tspan"]);
const PARSER = { plugins: ["typescript", "jsx"], sourceType: "module", errorRecovery: false };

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

function look(element) {
  const values = element.props.map((prop) => prop.loc.source).join(" ");
  return { values, words: new Set(values.match(/[\w-]+/g)) };
}

/** Drops the space that no browser shows, and changes nothing else. */
function dropHiddenSpace(node, names, isShown = false, isDrawn = false) {
  const isClosed = (child) => {
    if (child?.type !== ELEMENT || isShown) {
      return false;
    }
    const { values, words } = look(child);
    const isNamed =
      names.inline.has(child.tag) || words.values().some((word) => names.inline.has(word));
    if (isNamed || isInline(values) || HIDDEN.has(child.tag)) {
      return false;
    }
    return isDrawn ? !DRAWN_TEXT.has(child.tag) : CLOSED.has(child.tag);
  };
  const isKept = (child) => {
    const { values, words } = look(child);
    const isNamed =
      names.kept.has(child.tag) || words.values().some((word) => names.kept.has(word));
    return isShown || common.keepsSpace(values) || isNamed;
  };
  const trims = node.type !== ELEMENT || node.trims;
  node.children = node.children.filter((child, index, all) => {
    if (child.type !== TEXT || node.tag === "pre") {
      return true;
    }
    const [previous, next] = [all[index - 1], all[index + 1]];
    if (previous ? isClosed(previous) : trims) {
      child.content = child.content.trimStart();
    }
    if (next ? isClosed(next) : trims) {
      child.content = child.content.trimEnd();
    }
    return child.content !== "";
  });
  for (const child of node.children) {
    if (child.type === ELEMENT) {
      const isOpen = OPEN.includes(child.tag) && !isInline(look(child).values);
      const showsAll = isKept(child);
      child.trims = !showsAll && (isClosed(child) || isOpen);
      const isInSvg = child.tag === "svg" || (isDrawn && child.tag !== "foreignObject");
      dropHiddenSpace(child, names, showsAll, isInSvg);
    }
  }
}

function read(source, load) {
  const options = { sourceMap: false, ignoreEmpty: false };
  const { descriptor, errors } = load("@vue/compiler-sfc").parse(source, options);
  if (errors.length > 0) {
    throw errors[0];
  }
  return descriptor;
}

const parseCode = (text, load) => load("@babel/parser").parse(text, PARSER);

function comments(node, found = []) {
  for (const child of node.children ?? []) {
    if (child.type === COMMENT) {
      found.push(child.content);
    }
    comments(child, found);
  }
  return found;
}

function views(source, load) {
  const descriptor = read(source, load);
  const isStyleSheet = (lang) => !lang || ["css", "postcss", "pcss"].includes(lang);
  const block = (part) => part && { attributes: part.attrs, content: part.content };
  const script = (part) => {
    if (!part || (part.lang && !["js", "jsx", "ts", "tsx"].includes(part.lang))) {
      return block(part);
    }
    const plugins = PARSER.plugins.filter((name) => name !== "jsx" || part.lang !== "ts");
    const tree = load("@babel/parser").parse(part.content, { ...PARSER, plugins });
    const attributes = { ...part.attrs };
    if (attributes.generic) {
      const { program } = parseCode(`type T<${attributes.generic}> = 1`, load);
      attributes.generic = code(program);
    }
    const said = tree.comments.map((item) => common.comment(item.value));
    return { attributes, code: code(tree.program), comments: said };
  };
  const { template } = descriptor;
  const isMarkup = !template?.lang || template.lang === "html";
  return {
    script: script(descriptor.script),
    setup: script(descriptor.scriptSetup),
    template: template && { attributes: template.attrs, kept: isMarkup || template.content },
    comments: template?.ast ? comments(template.ast) : [],
    styles: descriptor.styles.map((part) => ({
      attributes: part.attrs,
      content: isStyleSheet(part.lang) ? common.sheet(part.content) : part.content.trim(),
    })),
    custom: descriptor.customBlocks.map((part) => ({ type: part.type, ...block(part) })),
  };
}

function outputs(source, load) {
  const { compile, parse } = load("@vue/compiler-dom");
  const { styles, template } = read(source, load);
  if (!template?.ast) {
    return [undefined];
  }
  const css = styles.map((part) => part.content).join("\n");
  const names = { inline: inlineNames(css), kept: common.keptNames(css) };
  const options = {
    ...{ comments: true, mode: "module", prefixIdentifiers: true },
    expressionPlugins: ["typescript"],
  };
  const build = (change) => {
    const errors = [];
    const onError = (error) => errors.push(error.message);
    const tree = parse(template.content, { ...options, onError });
    change(tree);
    const built = compile(tree, { ...options, onError });

    return [code(parseCode(built.code, load).program), errors];
  };
  const same = build(() => {});
  return [same, same, build((tree) => dropHiddenSpace(tree, names))];
}

module.exports = { outputs, views };
