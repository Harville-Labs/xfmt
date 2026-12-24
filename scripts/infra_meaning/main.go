// Checks that two versions of an HCL file or a Dockerfile mean the same, with the parsers of
// HashiCorp, BuildKit and shfmt. Nothing in xfmt itself uses this program.
//
// `infra_meaning hcl` and `infra_meaning dockerfile` read lines of a name, the old file and the
// new one, separated by tabs, and print a status and the name for each.
// `infra_meaning format FILE...` formats HCL in place with HashiCorp's own library, and names each
// file that it can't read. `damage` spreads random spaces through them instead.
package main

import (
	"bufio"
	"fmt"
	"os"
	"strings"
)

func main() {
	switch os.Args[1] {
	case "hcl":
		compareAll(compareHCL)
	case "dockerfile":
		compareAll(compareDockerfiles)
	case "format":
		rewriteAll(formatHCL)
	case "damage":
		rewriteAll(damageHCL)
	default:
		fmt.Fprintln(os.Stderr, "usage: infra_meaning hcl|dockerfile|format|damage")
		os.Exit(2)
	}
}

func rewriteAll(rewrite func(path string) error) {
	for _, path := range os.Args[2:] {
		if err := rewrite(path); err != nil {
			fmt.Printf("failed\t%s\n", path)
		}
	}
}

func compareAll(compare func(before, after []byte) string) {
	scanner := bufio.NewScanner(os.Stdin)
	scanner.Buffer(nil, 1<<20)
	for scanner.Scan() {
		parts := strings.Split(scanner.Text(), "\t")
		fmt.Printf("%s\t%s\n", comparePaths(compare, parts[1], parts[2]), parts[0])
	}
}

func comparePaths(compare func(before, after []byte) string, before, after string) string {
	old, err := os.ReadFile(before)
	if err != nil {
		return err.Error()
	}
	changed, err := os.ReadFile(after)
	if err != nil {
		return err.Error()
	}
	return compare(old, changed)
}
