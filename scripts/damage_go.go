// Spoils the layout of Go files without changing what they mean, to test formatters with.
//
// Its argument is `indent`, `space`, `column`, `break` or `import`. It reads lines of a name, a file
// and the place for the spoiled copy, separated by tabs, and prints a status and the name for each.
package main

import (
	"bufio"
	"bytes"
	"fmt"
	"go/ast"
	"go/parser"
	"go/scanner"
	"go/token"
	"hash/fnv"
	"math/rand"
	"os"
	"strings"
)

type item struct {
	start, end int
	kind       token.Token
}

func main() {
	lines := bufio.NewScanner(os.Stdin)
	lines.Buffer(nil, 1<<20)
	for lines.Scan() {
		parts := strings.Split(lines.Text(), "\t")
		fmt.Printf("%s\t%s\n", damage(os.Args[1], parts[1], parts[2]), parts[0])
	}
}

func damage(kind, before, after string) string {
	source, err := os.ReadFile(before)
	if err != nil {
		return "unreadable"
	}
	source = bytes.ReplaceAll(source, []byte("\r"), nil)
	files := token.NewFileSet()
	if _, err := parser.ParseFile(files, before, source, parser.SkipObjectResolution); err != nil {
		return "invalid"
	}
	seed := fnv.New64()
	seed.Write(source)
	random := rand.New(rand.NewSource(int64(seed.Sum64())))
	var spoiled []byte
	if kind == "import" {
		spoiled = shuffleImports(source, random)
	} else {
		spoiled = respace(kind, source, random)
	}
	if _, err := parser.ParseFile(files, before, spoiled, parser.SkipObjectResolution); err != nil {
		return "broke it: " + strings.ReplaceAll(err.Error(), "\t", " ")
	}
	if err := os.WriteFile(after, spoiled, 0o644); err != nil {
		return "unwritable"
	}
	return "damaged"
}

func items(source []byte) []item {
	files := token.NewFileSet()
	file := files.AddFile("", files.Base(), len(source))
	var reader scanner.Scanner
	reader.Init(file, source, nil, scanner.ScanComments)
	var result []item
	for {
		position, kind, text := reader.Scan()
		if kind == token.EOF {
			return result
		}
		if kind == token.SEMICOLON && text != ";" {
			continue
		}
		if text == "" {
			text = kind.String()
		}
		start := file.Offset(position)
		result = append(result, item{start, start + len(text), kind})
	}
}

func respace(kind string, source []byte, random *rand.Rand) []byte {
	var out bytes.Buffer
	end := 0
	previous := token.ILLEGAL
	for _, next := range items(source) {
		blank := string(source[end:next.start])
		out.WriteString(spoil(kind, blank, previous, next.kind, random))
		out.Write(source[next.start:next.end])
		end, previous = next.end, next.kind
	}
	out.Write(source[end:])
	return out.Bytes()
}

func spoil(kind, blank string, previous, next token.Token, random *rand.Rand) string {
	breaks := strings.Count(blank, "\n")
	switch kind {
	case "indent":
		if breaks > 0 {
			return strings.Repeat("\n", breaks)
		}
	case "column":
		if breaks == 0 && blank != "" {
			return " "
		}
	case "space":
		if breaks > 0 {
			return strings.Repeat("\n", breaks) + strings.Repeat(" ", random.Intn(9))
		}
		if blank == "" {
			return strings.Repeat(" ", random.Intn(4)/3)
		}
		if isBracket(previous) || isBracket(next) {
			return strings.Repeat(" ", random.Intn(3))
		}
		return []string{" ", "  ", "\t", " \t "}[random.Intn(4)]
	case "break":
		if breaks > 0 {
			return blank + strings.Repeat("\n", random.Intn(20)/17*2)
		}
		if canBreak(previous) && next != token.COMMENT && random.Intn(12) == 0 {
			return blank + "\n"
		}
	}
	return blank
}

func isBracket(kind token.Token) bool {
	switch kind {
	case token.LPAREN, token.RPAREN, token.LBRACK, token.RBRACK, token.LBRACE, token.RBRACE,
		token.COMMA, token.SEMICOLON:
		return true
	}
	return false
}

func canBreak(kind token.Token) bool {
	return kind.IsOperator() && kind != token.RPAREN && kind != token.RBRACK &&
		kind != token.RBRACE && kind != token.INC && kind != token.DEC
}

func shuffleImports(source []byte, random *rand.Rand) []byte {
	files := token.NewFileSet()
	file, err := parser.ParseFile(files, "", source, parser.ImportsOnly)
	if err != nil {
		return source
	}
	lines := bytes.SplitAfter(source, []byte("\n"))
	for _, declaration := range file.Decls {
		group, ok := declaration.(*ast.GenDecl)
		if !ok || !group.Lparen.IsValid() {
			continue
		}
		first := files.Position(group.Lparen).Line
		last := files.Position(group.Rparen).Line - 1
		if first < last && !bytes.Contains(bytes.Join(lines[first:last], nil), []byte("/*")) {
			block := lines[first:last]
			random.Shuffle(len(block), func(i, j int) { block[i], block[j] = block[j], block[i] })
		}
	}
	return bytes.Join(lines, nil)
}
