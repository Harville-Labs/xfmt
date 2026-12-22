const fs = require("node:fs");
const path = require("node:path");
const ts = require(path.resolve(process.argv[2], "typescript"));

const Kind = ts.SyntaxKind;
const KINDS = { ".ts": ts.ScriptKind.TS, ".mts": ts.ScriptKind.TS, ".cts": ts.ScriptKind.TS };
const PROPERTIES = [
  "operator",
  "token",
  "isTypeOf",
  "isTypeOnly",
  "isExportEquals",
  "keywordToken",
  "phaseModifier",
  "possiblyExhaustive",
];
const FLAGS =
  ts.NodeFlags.BlockScoped |
  ts.NodeFlags.OptionalChain |
  ts.NodeFlags.Namespace |
  ts.NodeFlags.GlobalAugmentation;
const LOGICAL = new Set([
  Kind.AmpersandAmpersandToken,
  Kind.BarBarToken,
  Kind.QuestionQuestionToken,
]);
const DROPPED = new Set([Kind.EmptyStatement, Kind.SemicolonClassElement]);
const BODIES = new Set([
  Kind.IfStatement,
  Kind.ForStatement,
  Kind.ForInStatement,
  Kind.ForOfStatement,
  Kind.WhileStatement,
  Kind.DoStatement,
  Kind.LabeledStatement,
  Kind.WithStatement,
]);

function read(file, text) {
  const kind = KINDS[path.extname(file)] ?? ts.ScriptKind.TSX;
  return ts.createSourceFile(file, text, ts.ScriptTarget.Latest, false, kind);
}

function isPropertyName(node, parent) {
  return parent.name === node && !ts.isJsxAttribute(parent) && !ts.isModuleDeclaration(parent);
}

function jsxChildren(node, source) {
  const parts = [];
  let text = "";
  const flush = () => {
    if (text) {
      parts.push(`text ${JSON.stringify(text)}`);
    }
    text = "";
  };
  for (const child of node.children) {
    if (ts.isJsxText(child)) {
      const lines = child.text.split("\n");
      const kept = lines
        .map((line, index) => {
          const start = index === 0 ? line : line.replace(/^[ \t\r]+/, "");
          return index === lines.length - 1 ? start : start.replace(/[ \t\r]+$/, "");
        })
        .filter((line) => line !== "")
        .join(" ");
      text += kept.replace(/[ \t]+/g, " ");
    } else if (
      ts.isJsxExpression(child) &&
      child.expression &&
      ts.isStringLiteral(child.expression) &&
      child.expression.text === " " &&
      !child.getFullText(source).includes("/")
    ) {
      text += " ";
    } else {
      flush();
      parts.push(...shape(child, node, source));
    }
  }
  flush();
  return parts;
}

/** ECMAScript reads `\r\n` in a template as `\n`, even in its raw text, but TypeScript keeps it. */
function rawText(node) {
  return (node.rawText ?? "").replaceAll("\r\n", "\n");
}

function bare(node) {
  return ts.isParenthesizedExpression(node) ? bare(node.expression) : node;
}

/** Lists the operands of `a && (b && c)`, which means the same however it is grouped. */
function operands(node, operator) {
  const inner = bare(node);
  return ts.isBinaryExpression(inner) && inner.operatorToken.kind === operator
    ? [...operands(inner.left, operator), ...operands(inner.right, operator)]
    : [inner];
}

/** Lists what is in a node. The order of `declare`, `private` and other modifiers means nothing. */
function children(node) {
  const found = [];
  ts.forEachChild(node, (child) => void found.push(child));
  const modifiers = found.filter(ts.isModifier).sort((left, right) => left.kind - right.kind);
  return [...modifiers, ...found.filter((child) => !ts.isModifier(child))];
}

function shape(root, rootParent, source) {
  const out = [];
  const visit = (node, parent) => {
    const kind = node.kind;
    if (kind === Kind.ParenthesizedExpression) {
      const isDirective =
        parent.kind === Kind.ExpressionStatement && ts.isStringLiteral(node.expression);
      if (isDirective) {
        out.push("not a directive");
      }
      return visit(node.expression, parent);
    }
    if (kind === Kind.ParenthesizedType) {
      return visit(node.type, parent);
    }
    if ((ts.isUnionTypeNode(node) || ts.isIntersectionTypeNode(node)) && node.types.length === 1) {
      return visit(node.types[0], parent);
    }
    if (DROPPED.has(kind) && !BODIES.has(parent.kind)) {
      return;
    }
    const hasText = ts.isStringLiteral(node) || ts.isIdentifier(node) || ts.isNumericLiteral(node);
    if (hasText && isPropertyName(node, parent)) {
      out.push(`name ${node.text}`);
      return;
    }
    if (ts.isBinaryExpression(node) && LOGICAL.has(node.operatorToken.kind)) {
      const operator = node.operatorToken.kind;
      out.push(`${kind} ${operator}`);
      operands(node, operator).forEach((operand) => visit(operand, node));
      out.push("end");
      return;
    }
    if (kind === Kind.RegularExpressionLiteral) {
      const flags = node.text.lastIndexOf("/") + 1;
      out.push(node.text.slice(0, flags) + [...node.text.slice(flags)].sort().join(""));
      return;
    }
    const extra = PROPERTIES.filter((name) => node[name]).map((name) => `${name}=${node[name]}`);
    const text = typeof node.text === "string" && kind !== Kind.SourceFile ? node.text : "";
    out.push(`${kind} ${node.flags & FLAGS} ${extra} ${text} ${rawText(node)}`);
    if (ts.isJsxElement(node) || ts.isJsxFragment(node)) {
      if (node.openingElement) {
        visit(node.openingElement, node);
      }
      out.push(...jsxChildren(node, source));
    } else {
      children(node).forEach((child) => visit(child, node));
    }
    out.push("end");
  };
  visit(root, rootParent);
  return out;
}

function comments(source) {
  const text = source.text;
  const found = [];
  const visit = (node) => {
    const children = node.getChildren(source);
    if (children.length === 0 && node.kind !== Kind.JsxText) {
      const start = node.kind === Kind.EndOfFileToken ? node.end : node.getStart(source, false);
      const trivia = text.slice(node.pos, start);
      const isFound = trivia.includes("/");
      found.push(...(isFound ? (trivia.match(/\/\/[^\n]*|\/\*[^]*?\*\//g) ?? []) : []));
    }
    children.forEach(visit);
  };
  visit(source);
  return found.map((comment) => comment.replace(/\s+/g, ""));
}

function compare(file, before, after) {
  const old = read(file, before);
  if (old.parseDiagnostics.length > 0) {
    return "unparseable";
  }
  const result = read(file, after);
  if (result.parseDiagnostics.length > 0) {
    return "meaning changed";
  }
  if (shape(old, old, old).join("\n") !== shape(result, result, result).join("\n")) {
    return "meaning changed";
  }
  const [expected, actual] = [comments(old), comments(result)];
  if (expected.join("\n") === actual.join("\n")) {
    return "same";
  }
  const isReordered = expected.sort().join("\n") === actual.sort().join("\n");
  return isReordered ? "comments reordered" : "comments lost";
}

for (const line of fs.readFileSync(0, "utf8").split("\n").filter(Boolean)) {
  const [name, before, after] = line.split("\t");
  let status;
  try {
    status = compare(name, fs.readFileSync(before, "utf8"), fs.readFileSync(after, "utf8"));
  } catch (error) {
    status = `checker failed: ${error.message.split("\n")[0]}`;
  }
  console.log(`${status}\t${name}`);
}
