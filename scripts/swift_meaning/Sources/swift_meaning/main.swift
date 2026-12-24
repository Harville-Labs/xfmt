import Foundation
import SwiftParser
import SwiftSyntax

struct Contents: Equatable {
  var syntax: [String] = []
  var comments: [String] = []
}

func isDropped(_ token: TokenSyntax) -> Bool {
  token.tokenKind == .comma
    && token.nextToken(viewMode: .sourceAccurate)?.tokenKind == .rightSquare
    && (token.parent?.is(ArrayElementSyntax.self) == true
      || token.parent?.is(DictionaryElementSyntax.self) == true)
}

func addComments(_ trivia: Trivia, to comments: inout [String]) {
  for piece in trivia {
    switch piece {
    case .lineComment(let text), .blockComment(let text), .docLineComment(let text),
      .docBlockComment(let text):
      let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
      comments.append(
        lines.map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: "\n"))
    default: break
    }
  }
}

func read(_ node: Syntax, into contents: inout Contents) {
  guard let token = node.as(TokenSyntax.self) else {
    contents.syntax.append("\(node.kind)")
    for child in node.children(viewMode: .sourceAccurate) {
      read(child, into: &contents)
    }
    contents.syntax.append("end")
    return
  }
  addComments(token.leadingTrivia, to: &contents.comments)
  if !isDropped(token) {
    contents.syntax.append("token \(token.tokenKind)")
  }
  addComments(token.trailingTrivia, to: &contents.comments)
}

func contents(of path: Substring) throws -> Contents? {
  let source = try String(contentsOfFile: String(path), encoding: .utf8)
  let tree = Parser.parse(source: source.replacingOccurrences(of: "\r\n", with: "\n"))
  var contents = Contents()
  read(Syntax(tree), into: &contents)
  return tree.hasError ? nil : contents
}

while let line = readLine() {
  let parts = line.split(separator: "\t")
  guard parts.count == 3 else { continue }
  let status: String
  switch (try contents(of: parts[1]), try contents(of: parts[2])) {
  case (nil, _): status = "unparseable"
  case (_, nil): status = "broken"
  case (let before?, let after?):
    if before.syntax != after.syntax {
      status = "changed"
    } else {
      status = before.comments == after.comments ? "same" : "comments changed"
    }
  }
  print("\(status)\t\(parts[0])")
}
