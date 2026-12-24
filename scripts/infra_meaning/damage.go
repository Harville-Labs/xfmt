package main

import (
	"bytes"
	"math/rand/v2"
	"os"

	"github.com/hashicorp/hcl/v2"
	"github.com/hashicorp/hcl/v2/hclsyntax"
)

// damageHCL spreads random spaces between the tokens of a file, where they mean nothing.
func damageHCL(path string) error {
	source, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	tokens, _ := hclsyntax.LexConfig(source, path, hcl.InitialPos)
	chance := rand.New(rand.NewPCG(1, uint64(len(source))))
	var out bytes.Buffer
	previous := 0
	last := hclsyntax.TokenNewline
	for _, token := range tokens {
		gap := source[previous:token.Range.Start.Byte]
		previous = token.Range.End.Byte
		switch {
		case isText(last, token.Type):
			out.Write(gap)
		case len(gap) > 0:
			out.WriteString("    "[:1+chance.IntN(4)])
		case chance.IntN(4) == 0:
			out.WriteString("  "[:1+chance.IntN(2)])
		}
		out.Write(token.Bytes)
		last = token.Type
	}
	return os.WriteFile(path, out.Bytes(), 0o644)
}

func isText(before, after hclsyntax.TokenType) bool {
	switch before {
	case hclsyntax.TokenOQuote, hclsyntax.TokenOHeredoc, hclsyntax.TokenQuotedLit, hclsyntax.TokenStringLit:
		return true
	}
	switch after {
	case hclsyntax.TokenCQuote, hclsyntax.TokenCHeredoc, hclsyntax.TokenQuotedLit, hclsyntax.TokenStringLit:
		return true
	}
	isTemplate := after == hclsyntax.TokenTemplateInterp || after == hclsyntax.TokenTemplateControl
	return isTemplate && before == hclsyntax.TokenTemplateSeqEnd || after == hclsyntax.TokenEOF
}
