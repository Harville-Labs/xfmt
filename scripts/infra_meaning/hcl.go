package main

import (
	"errors"
	"fmt"
	"os"
	"reflect"
	"slices"
	"sort"
	"strings"

	"github.com/hashicorp/hcl/v2"
	"github.com/hashicorp/hcl/v2/hclsyntax"
	"github.com/hashicorp/hcl/v2/hclwrite"
	"github.com/zclconf/go-cty/cty"
)

var legacyTypes = strings.NewReplacer(
	`"string"`, "string", `"list"`, "list(string)", `"map"`, "map(string)",
)

func formatHCL(path string) error {
	source, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	if _, problems := hclsyntax.ParseConfig(source, path, hcl.InitialPos); problems.HasErrors() {
		return errors.New(problems.Error())
	}
	return os.WriteFile(path, hclwrite.Format(source), 0o644)
}

func compareHCL(before, after []byte) string {
	old, problems := hclsyntax.ParseConfig(before, "before", hcl.InitialPos)
	if problems.HasErrors() {
		return "unparseable"
	}
	changed, problems := hclsyntax.ParseConfig(after, "after", hcl.InitialPos)
	switch {
	case problems.HasErrors():
		return "broken"
	case dumpBody(old.Body.(*hclsyntax.Body), nil) != dumpBody(changed.Body.(*hclsyntax.Body), nil):
		return "code differs"
	case !slices.Equal(hclComments(before), hclComments(after)):
		return "comments differ"
	}
	return "same"
}

func hclComments(source []byte) []string {
	tokens, _ := hclsyntax.LexConfig(source, "", hcl.InitialPos)
	var comments []string
	for _, token := range tokens {
		if token.Type == hclsyntax.TokenComment {
			comments = append(comments, strings.TrimSpace(strings.ReplaceAll(string(token.Bytes), "\r\n", "\n")))
		}
	}
	return comments
}

func dumpBody(body *hclsyntax.Body, around []string) string {
	var out strings.Builder
	var attributes []*hclsyntax.Attribute
	for _, attribute := range body.Attributes {
		attributes = append(attributes, attribute)
	}
	sort.Slice(attributes, func(i, j int) bool {
		return attributes[i].SrcRange.Start.Byte < attributes[j].SrcRange.Start.Byte
	})
	for _, attribute := range attributes {
		if attribute.Name == "type" && slices.Equal(around, []string{"variable"}) {
			fmt.Fprintf(&out, "type = %s\n", dumpType(attribute.Expr))
			continue
		}
		fmt.Fprintf(&out, "%s = ", attribute.Name)
		dump(&out, reflect.ValueOf(attribute.Expr))
		out.WriteByte('\n')
	}
	for _, block := range body.Blocks {
		inside := append(slices.Clone(around), block.Type)
		fmt.Fprintf(&out, "%s %q {\n%s}\n", block.Type, block.Labels, dumpBody(block.Body, inside))
	}
	return out.String()
}

func dumpType(expression hclsyntax.Expression) string {
	if value, problems := expression.Value(nil); !problems.HasErrors() && value.Type() == cty.String {
		return legacyTypes.Replace(fmt.Sprintf("%q", value.AsString()))
	}
	switch word := hcl.ExprAsKeyword(expression); word {
	case "":
	case "list", "map", "set":
		return word + "(any)"
	default:
		return word
	}
	if call, problems := hcl.ExprCall(expression); !problems.HasErrors() && len(call.Arguments) == 1 {
		if word := hcl.ExprAsKeyword(call.Arguments[0]); word != "" {
			return fmt.Sprintf("%s(%s)", call.Name, word)
		}
	}
	var out strings.Builder
	dump(&out, reflect.ValueOf(expression))
	return out.String()
}

// dump writes every part of an expression but where it is in the file.
func dump(out *strings.Builder, value reflect.Value) {
	if !value.IsValid() {
		out.WriteString("nil")
		return
	}
	switch part := value.Interface().(type) {
	case *hclsyntax.TemplateWrapExpr:
		dump(out, reflect.ValueOf(part.Wrapped))
		return
	case *hclsyntax.ParenthesesExpr:
		dump(out, reflect.ValueOf(part.Expression))
		return
	case *hclsyntax.Operation:
		fmt.Fprintf(out, "operation %p", part)
		return
	case cty.Value:
		out.WriteString(part.GoString())
		return
	case hcl.Range, []hcl.Range:
		return
	}
	switch value.Kind() {
	case reflect.Pointer, reflect.Interface:
		if value.IsNil() {
			out.WriteString("nil")
			return
		}
		dump(out, value.Elem())
	case reflect.Struct:
		fmt.Fprintf(out, "%s{", value.Type())
		for index := range value.NumField() {
			if value.Type().Field(index).IsExported() {
				dump(out, value.Field(index))
				out.WriteByte(';')
			}
		}
		out.WriteByte('}')
	case reflect.Slice:
		out.WriteByte('[')
		for index := range value.Len() {
			dump(out, value.Index(index))
			out.WriteByte(',')
		}
		out.WriteByte(']')
	default:
		fmt.Fprintf(out, "%#v", value.Interface())
	}
}
