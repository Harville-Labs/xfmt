package main

import (
	"bytes"
	"fmt"
	"regexp"
	"slices"
	"strings"

	"github.com/moby/buildkit/frontend/dockerfile/parser"
	"mvdan.cc/sh/v3/syntax"
)

var (
	comment = regexp.MustCompile(`(?m)^[ \t]*#.*$`)
	shell   = regexp.MustCompile(`(?i)^(RUN|CMD|ENTRYPOINT|HEALTHCHECK)$`)
)

func compareDockerfiles(before, after []byte) string {
	old, err := parser.Parse(bytes.NewReader(before))
	if err != nil {
		return "unparseable"
	}
	changed, err := parser.Parse(bytes.NewReader(after))
	switch {
	case err != nil:
		return "broken"
	case old.EscapeToken != changed.EscapeToken:
		return "escape differs"
	case len(old.AST.Children) != len(changed.AST.Children):
		return "code differs"
	}
	for index, node := range old.AST.Children {
		if status := compareNodes(node, changed.AST.Children[index]); status != "same" {
			return status
		}
	}
	if !slices.Equal(dockerComments(before), dockerComments(after)) {
		return "comments differ"
	}
	return "same"
}

func dockerComments(source []byte) []string {
	var comments []string
	for _, line := range comment.FindAllString(string(source), -1) {
		comments = append(comments, strings.TrimSpace(line))
	}
	return comments
}

func compareNodes(old, changed *parser.Node) string {
	upperWords(old)
	upperWords(changed)
	isTrigger := strings.EqualFold(old.Value, "onbuild") && strings.EqualFold(changed.Value, "onbuild")
	if isTrigger && old.Next != nil && changed.Next != nil {
		return compareNodes(old.Next.Children[0], changed.Next.Children[0])
	}
	before, after := dumpNode(old), dumpNode(changed)
	if before == after {
		return "same"
	}
	if !shell.MatchString(old.Value) || dumpHead(old) != dumpHead(changed) {
		return "code differs"
	}
	commands, same := shellOf(old), shellOf(changed)
	if commands == "" || commands != same {
		return "command differs"
	}
	return "same"
}

// upperWords writes the `as` of `FROM a as b` and the `cmd` of HEALTHCHECK in uppercase.
func upperWords(node *parser.Node) {
	if strings.EqualFold(node.Value, "from") && node.Next != nil && node.Next.Next != nil {
		node.Next.Next.Value = strings.ToUpper(node.Next.Next.Value)
	}
	if strings.EqualFold(node.Value, "healthcheck") && node.Next != nil {
		node.Next.Value = strings.ToUpper(node.Next.Value)
	}
}

func dumpHead(node *parser.Node) string {
	return fmt.Sprintf("%s %q %+v %v", strings.ToLower(node.Value), node.Flags, node.Heredocs, node.Attributes)
}

func dumpNode(node *parser.Node) string {
	var out strings.Builder
	out.WriteString(dumpHead(node))
	for next := node.Next; next != nil; next = next.Next {
		fmt.Fprintf(&out, " %q", next.Value)
		for _, child := range next.Children {
			fmt.Fprintf(&out, " (%s)", dumpNode(child))
		}
	}
	for _, child := range node.Children {
		fmt.Fprintf(&out, " (%s)", dumpNode(child))
	}
	return out.String()
}

// shellOf returns the command that a shell runs, laid out by shfmt, or nothing if it can't be read.
func shellOf(node *parser.Node) string {
	if node.Next == nil {
		return ""
	}
	command := node.Next
	if command.Value == "CMD" && command.Next != nil {
		command = command.Next
	}
	text := command.Value
	file, err := syntax.NewParser().Parse(strings.NewReader(text), "")
	if err != nil {
		return ""
	}
	var out bytes.Buffer
	if err := syntax.NewPrinter(syntax.Minify(true)).Print(&out, file); err != nil {
		return ""
	}
	return out.String()
}
