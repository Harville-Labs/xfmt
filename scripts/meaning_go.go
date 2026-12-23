// Checks that two versions of a Go file mean the same, using only Go's own packages.
//
// It reads lines of a name, the old file and the new one, separated by tabs, and prints a status
// and the name for each.
package main

import (
	"bufio"
	"fmt"
	"go/ast"
	"go/build/constraint"
	"go/constant"
	"go/parser"
	"go/token"
	"iter"
	"os"
	"reflect"
	"slices"
	"strings"
	"unicode"
)

type summary struct {
	code       string
	imports    []string
	comments   []string
	directives []string
	constraint string
}

func main() {
	scanner := bufio.NewScanner(os.Stdin)
	scanner.Buffer(nil, 1<<20)
	for scanner.Scan() {
		parts := strings.Split(scanner.Text(), "\t")
		fmt.Printf("%s\t%s\n", compare(parts[1], parts[2]), parts[0])
	}
}

func compare(before, after string) string {
	old, err := read(before)
	if err != nil {
		return "unparseable"
	}
	changed, err := read(after)
	switch {
	case err != nil:
		return "broken"
	case old.code != changed.code:
		return "code differs"
	case !slices.Equal(old.imports, changed.imports):
		return "imports differ"
	case !slices.Equal(old.directives, changed.directives):
		return "directives differ"
	case old.constraint != changed.constraint:
		return "constraint differs"
	case slices.Equal(old.comments, changed.comments):
		return "same"
	}
	slices.Sort(old.comments)
	slices.Sort(changed.comments)
	if !slices.Equal(old.comments, changed.comments) {
		return "comments differ"
	}
	return "same"
}

func read(path string) (*summary, error) {
	files := token.NewFileSet()
	file, err := parser.ParseFile(files, path, nil, parser.ParseComments|parser.SkipObjectResolution)
	if err != nil {
		return nil, err
	}
	result := &summary{}
	var code strings.Builder
	code.WriteString(file.Name.Name)
	for _, declaration := range file.Decls {
		if group, ok := declaration.(*ast.GenDecl); ok && group.Tok == token.IMPORT {
			for _, spec := range group.Specs {
				spec := spec.(*ast.ImportSpec)
				line := spec.Path.Value[1 : len(spec.Path.Value)-1]
				if spec.Name != nil {
					line = spec.Name.Name + " " + line
				}
				result.imports = append(result.imports, line)
				result.addDirectives(line, group.Doc)
			}
			continue
		}
		write(&code, reflect.ValueOf(declaration))
		switch declaration := declaration.(type) {
		case *ast.FuncDecl:
			result.addDirectives(declaration.Name.Name, declaration.Doc)
		case *ast.GenDecl:
			result.addDirectives(fmt.Sprint(declaration.Tok), declaration.Doc)
			for _, spec := range declaration.Specs {
				if spec, ok := spec.(*ast.ValueSpec); ok {
					result.addDirectives(spec.Names[0].Name, spec.Doc)
				}
			}
		}
	}
	slices.Sort(result.imports)
	result.imports = slices.Compact(result.imports)
	result.code = code.String()
	result.addComments(file)
	return result, nil
}

func (result *summary) addDirectives(owner string, group *ast.CommentGroup) {
	if group == nil {
		return
	}
	for _, comment := range group.List {
		if strings.HasPrefix(comment.Text, "//go:") || strings.HasPrefix(comment.Text, "//export ") {
			result.directives = append(result.directives, owner+" "+strings.TrimSpace(comment.Text))
		}
	}
}

func commentLines(file *ast.File) iter.Seq[string] {
	return func(yield func(string) bool) {
		for _, group := range file.Comments {
			for _, comment := range group.List {
				if !yieldLines(comment.Text, yield) {
					return
				}
			}
		}
	}
}

func yieldLines(text string, yield func(string) bool) bool {
	for line := range strings.SplitSeq(text, "\n") {
		if !yield(line) {
			return false
		}
	}
	return true
}

func condition(line string) string {
	text := strings.TrimSpace(line)
	if parsed, err := constraint.Parse(text); err == nil {
		return parsed.String()
	}
	return text
}

func (result *summary) addComments(file *ast.File) {
	var old, conditions []string
	for line := range commentLines(file) {
		switch {
		case constraint.IsGoBuild(line):
			conditions = append(conditions, condition(line))
		case constraint.IsPlusBuild(line):
			old = append(old, condition(line))
		default:
			if text := strings.Map(dropRewritten, line); text != "" {
				result.comments = append(result.comments, text)
			}
		}
	}
	if len(conditions) == 0 {
		if condition, err := constraint.Parse("//go:build (" + strings.Join(old, ") && (") + ")"); err == nil {
			conditions = append(conditions, condition.String())
		} else {
			conditions = old
		}
	}
	result.constraint = strings.Join(conditions, "\n")
}

func dropRewritten(letter rune) rune {
	if unicode.IsSpace(letter) || strings.ContainsRune("•*+-.)#`'“”/", letter) {
		return -1
	}
	return letter
}

func write(out *strings.Builder, value reflect.Value) {
	switch value.Kind() {
	case reflect.Interface, reflect.Pointer:
		if value.IsNil() {
			out.WriteString("nil ")
			return
		}
		if inner, ok := value.Interface().(*ast.ParenExpr); ok {
			write(out, reflect.ValueOf(inner.X))
			return
		}
		if fields, ok := value.Interface().(*ast.FieldList); ok && len(fields.List) == 0 {
			out.WriteString("nil ")
			return
		}
		write(out, value.Elem())
	case reflect.Slice:
		out.WriteString("[ ")
		for index := range value.Len() {
			item := value.Index(index)
			if item.CanInterface() {
				if _, ok := item.Interface().(*ast.EmptyStmt); ok {
					continue
				}
			}
			write(out, item)
		}
		out.WriteString("] ")
	case reflect.Struct:
		writeStruct(out, value)
	default:
		fmt.Fprintf(out, "%q ", fmt.Sprint(value.Interface()))
	}
}

func writeStruct(out *strings.Builder, value reflect.Value) {
	kind := value.Type()
	out.WriteString(kind.Name() + "{ ")
	if literal, ok := value.Interface().(ast.BasicLit); ok && literal.Kind != token.STRING {
		number := constant.MakeFromLiteral(literal.Value, literal.Kind, 0)
		fmt.Fprintf(out, "%v %s } ", literal.Kind, number.ExactString())
		return
	}
	for index := range kind.NumField() {
		field := kind.Field(index)
		switch field.Name {
		case "Doc", "Comment", "Obj", "Implicit":
			continue
		case "Ellipsis", "Assign":
			if position, ok := value.Field(index).Interface().(token.Pos); ok {
				fmt.Fprintf(out, "%v ", position.IsValid())
				continue
			}
		}
		if field.Type != reflect.TypeFor[token.Pos]() {
			write(out, value.Field(index))
		}
	}
	out.WriteString("} ")
}
