#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{file_formats, format_file};

/// The expected texts are what gofmt writes.
#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.go", source, expected);
}

#[test]
fn blocks_are_indented_with_tabs() {
    formats(
        r"package a
func f(x int) int{
if x>1{
  return x
}else if x<0 { return -x } else {
for i:=0;i<x;i++{ g(i) }
}
switch y:=x;y{
  case 1,2: g(1)
      default:
}
return 0 }
",
        r"package a

func f(x int) int {
	if x > 1 {
		return x
	} else if x < 0 {
		return -x
	} else {
		for i := 0; i < x; i++ {
			g(i)
		}
	}
	switch y := x; y {
	case 1, 2:
		g(1)
	default:
	}
	return 0
}
",
    );
}

#[test]
fn spaces_show_which_operator_binds_tighter() {
    formats(
        r"package a

var a = x*y+z
var b = x + y
var c = f(x+y, z*2, x*y + z)
var d = s[a+1:b]
var e = 1<<n - 1
var g = x / *p
var h = - -x + (a+b)*c
",
        r"package a

var a = x*y + z
var b = x + y
var c = f(x+y, z*2, x*y+z)
var d = s[a+1 : b]
var e = 1<<n - 1
var g = x / *p
var h = - -x + (a+b)*c
",
    );
}

#[test]
fn struct_fields_and_their_tags_line_up() {
    formats(
        r#"package a
type T struct {
Name string `json:"name"` // the name
A, B int
LongerName  map[string]int `json:"longer"`

*Embedded
C chan<- int
}
"#,
        r#"package a

type T struct {
	Name       string `json:"name"` // the name
	A, B       int
	LongerName map[string]int `json:"longer"`

	*Embedded
	C chan<- int
}
"#,
    );
}

#[test]
fn values_in_a_block_line_up() {
    formats(
        r"package a
const (
A = iota // first
Longer
B int = 2
)
var (
x, y = 1, 2
long string
)
",
        r"package a

const (
	A = iota // first
	Longer
	B int = 2
)

var (
	x, y = 1, 2
	long string
)
",
    );
}

#[test]
fn keys_of_similar_length_line_up() {
    formats(
        r#"package a
var m = map[string]int{
"a": 1,
"longer": 2, // two
"a key that is much longer than all the others in this map": 3,
"b": 4,
}
"#,
        r#"package a

var m = map[string]int{
	"a":      1,
	"longer": 2, // two
	"a key that is much longer than all the others in this map": 3,
	"b": 4,
}
"#,
    );
}

#[test]
fn short_functions_stay_on_one_line() {
    formats(
        r"package a
func a() int { return 1 }
func longer() int { return 2 }
func empty() {}
var f = func(x int) int { return x+1 }
type E struct{}
type I interface{ M() }
",
        r"package a

func a() int      { return 1 }
func longer() int { return 2 }
func empty()      {}

var f = func(x int) int { return x + 1 }

type E struct{}
type I interface{ M() }
",
    );
}

#[test]
fn long_lines_are_never_wrapped() {
    formats(
        r#"package a

var message = fmt.Sprintf("%s %s %s %s %s", firstArgument, secondArgument, thirdArgument, fourthArgument, fifthArgument)
"#,
        r#"package a

var message = fmt.Sprintf("%s %s %s %s %s", firstArgument, secondArgument, thirdArgument, fourthArgument, fifthArgument)
"#,
    );
}

#[test]
fn line_breaks_inside_brackets_stay() {
    formats(
        r"package a
func f() {
g(a,
b,
  c)
g(
a, b,
)
x := a+
b +
c
return x.
Foo().
Bar()
}
",
        r"package a

func f() {
	g(a,
		b,
		c)
	g(
		a, b,
	)
	x := a +
		b +
		c
	return x.
		Foo().
		Bar()
}
",
    );
}

#[test]
fn imports_are_sorted_within_a_block() {
    formats(
        r#"package a
import (
"os"
"fmt"
b "bytes" // buffers

"example.com/z"
"example.com/a"
"example.com/a"
)
"#,
        r#"package a

import (
	b "bytes" // buffers
	"fmt"
	"os"

	"example.com/a"
	"example.com/z"
)
"#,
    );
}

#[test]
fn empty_lines_shrink_to_one() {
    formats(
        r"package a



var x int



func f() {


	g()


	h()

}
func g() {}
",
        r"package a

var x int

func f() {

	g()

	h()

}
func g() {}
",
    );
}

#[test]
fn labels_stand_one_level_out() {
    formats(
        r"package a
func f() {
outer: for {
select {
case x := <-c: break outer
case d<-1:
default: continue outer }
}
}
",
        r"package a

func f() {
outer:
	for {
		select {
		case x := <-c:
			break outer
		case d <- 1:
		default:
			continue outer
		}
	}
}
",
    );
}

#[test]
fn build_conditions_are_kept_and_moved_up() {
    formats(
        r"// Copyright

// +build linux,amd64 !cgo

package a
",
        r"// Copyright

//go:build (linux && amd64) || !cgo
// +build linux,amd64 !cgo

package a
",
    );
}

#[test]
fn build_condition_gets_spaces() {
    formats(
        r"//go:build linux&&(amd64||arm64)
package a
",
        r"//go:build linux && (amd64 || arm64)

package a
",
    );
}

#[test]
fn directives_go_behind_the_documentation() {
    formats(
        r"package a

//go:noinline
// f does it.
func f() {}

//go:embed a.txt
var text string

//go:generate stringer -type=T
",
        r"package a

// f does it.
//
//go:noinline
func f() {}

//go:embed a.txt
var text string

//go:generate stringer -type=T
",
    );
}

#[test]
fn documentation_gets_lists_headings_and_code() {
    formats(
        r"package a

// f does it.
// * one
// * two
//
// # Heading
// Like this:
//   code()
// 1) first
// ``quoted''
func f() {}
",
        r"package a

// f does it.
// * one
// * two
//
// # Heading
// Like this:
//
//	code()
//
// 1) first
// “quoted”
func f() {}
",
    );
}

#[test]
fn the_code_above_an_import_of_c_stays() {
    formats(
        r#"package a

// #include <stdio.h>
//   static int  x;
import "C"

/*
#include <a.h>
   int  y;
*/
import "C"
"#,
        r#"package a

// #include <stdio.h>
//   static int  x;
import "C"

/*
#include <a.h>
   int  y;
*/
import "C"
"#,
    );
}

#[test]
fn comments_stay_in_place() {
    formats(
        r"package a

/* before */ func f(a /* first */ int, /* second */ b int) { // behind
// inside
x := 1 // one
longer := 2 // two
/* a
   b */

// last
}
",
        r"package a

/* before */
func f(a /* first */ int /* second */, b int) { // behind
	// inside
	x := 1      // one
	longer := 2 // two
	/* a
	   b */

	// last
}
",
    );
}

#[test]
fn raw_strings_keep_their_lines() {
    formats(
        r#"package a

var x = []string{
`a
  b	`, "c",
}
"#,
        r#"package a

var x = []string{
	`a
  b	`, "c",
}
"#,
    );
}

#[test]
fn numbers_get_lower_case_prefixes() {
    formats(
        r"package a

var x = []float64{0XFF, 0B1, 0O7, 1E3, 0X1P-2, 010i}
",
        r"package a

var x = []float64{0xFF, 0b1, 0o7, 1e3, 0x1p-2, 10i}
",
    );
}

#[test]
fn type_parameters_are_formatted() {
    formats(
        r"package a
type T[P any,Q interface{~int|string}] struct { p P }
type A[P *C,] int
func F [K comparable,V any](m map[K]V) {}
var x = F[int,string]
",
        r"package a

type T[P any, Q interface{ ~int | string }] struct{ p P }
type A[P *C,] int

func F[K comparable, V any](m map[K]V) {}

var x = F[int, string]
",
    );
}

#[test]
fn needless_parentheses_and_semicolons_go() {
    formats(
        r"package a
func f() { if (x) { ; g(); ; } ; for (y) {}; return }
func g(a (int)) (b (string))
",
        r"package a

func f() {
	if x {
		g()
	}
	for y {
	}
	return
}
func g(a int) (b string)
",
    );
}

#[test]
fn channels_and_variadic_parameters_are_formatted() {
    formats(
        r"package a
func f(a <-chan int, b chan<- chan int, c ...string) (d, e int) { a <- 1; g(c...); return }
",
        r"package a

func f(a <-chan int, b chan<- chan int, c ...string) (d, e int) { a <- 1; g(c...); return }
",
    );
}

#[track_caller]
fn refuses(source: &str, line: usize, reason: &str) {
    let error = format_file("a.go", source).unwrap_err();
    let at = source[..error.offset].matches('\n').count() + 1;
    assert_eq!((at, error.reason.contains(reason)), (line, true), "{error}");
}

#[test]
fn files_with_mistakes_are_left_alone() {
    refuses(
        "package a\n\nfunc f() {\n\tg(\n}\n",
        5,
        "a value is missing",
    );
    refuses("package a\n\nvar x = \"b\n", 3, "never closed");
    refuses("func f() {}\n", 1, "starts with `package`");
    refuses(
        "package a\n\nvar x int\n\nimport \"b\"\n",
        5,
        "imports have to come first",
    );
    refuses("package a\n\nvar x = 089\n", 3, "not valid Go");
}

/// gofmt itself needs two rounds for the first, since `f` looks short only on its last line.
#[test]
fn a_second_run_changes_nothing() {
    formats(
        "package a\n\nfunc f[T interface{\nm()\n}]() {}\n",
        "package a\n\nfunc f[T interface {\n\tm()\n}]() {\n}\n",
    );
}

#[test]
fn hostile_input_ends_in_linear_time_and_bounded_stack() {
    let fragments = [
        "(",
        "[",
        "{",
        "}",
        "x.",
        "x(",
        "[]",
        "*",
        "<-",
        "- ",
        "a+",
        "a*b+",
        "func(",
        "func(){",
        "if x {",
        "x:",
        "switch{case x:",
        "struct{a ",
        "map[",
        "chan ",
        "/**/",
        "//\n",
        "x,",
        "/* a */ ",
        "T{",
        "T{a:",
        "a[b:",
        "\n",
        "`",
        "\"",
        ";",
        "x\n",
        "!(",
        "//a\n\n",
        "&T{{",
        "x /*a*/ ",
        "[...]",
        "interface{",
        "case ",
        "\"a\"\n",
    ];
    let starts = [
        "",
        "package a\n",
        "package a\nvar x = ",
        "package a\nfunc f() {\n",
    ];
    let more = [
        "package a\nimport (\n",
        "package a\ntype T[",
        "package a\nconst (\n",
    ];
    for start in starts.into_iter().chain(more) {
        for fragment in fragments {
            for end in ["", "}\n", ")\n"] {
                let source = start.to_owned() + &fragment.repeat(20_000) + end;
                let begin = Instant::now();
                let _ = format_file("a.go", &source);
                let time = begin.elapsed();
                assert!(
                    time < Duration::from_secs(5),
                    "{start:?} {fragment:?}: {time:?}"
                );
            }
        }
    }
}

#[test]
fn code_that_is_nested_as_deeply_as_allowed_fits_on_the_stack() {
    let nested = [
        ("x = ", "(", "1", ")"),
        ("x = ", "f(", "1", ")"),
        ("x = ", "[]T{", "1", "}"),
        ("x = ", "T{{\na: ", "1", ",\n}}"),
        ("x = ", "a", "", ".f(1)"),
        ("x = a", "", "", ".b"),
        ("x = a", "", "", " + b*c"),
        ("x = ", "a*(b + ", "1", ")"),
        ("x = ", "- ", "1", ""),
        ("x = ", "func() int { return ", "1", " }"),
        ("x = ", "func() {\n", "f()", "\n}"),
        ("", "if x {\n", "f()", "\n}"),
        ("", "if x {\n} else ", "{\n}", ""),
        ("", "switch {\ncase x:\n", "f()", "\n}"),
        ("var x ", "struct{ a ", "int", " }"),
        ("var x ", "func(a ", "int", ")"),
        ("var x ", "map[string]", "int", ""),
        ("", "a:\n", "f()", ""),
    ];
    for (start, open, inside, close) in nested {
        for count in [100, 295, 299, 590, 1190] {
            let (open, close) = (open.repeat(count), close.repeat(count));
            let source = format!("package a\n\nfunc f() {{\n\t{start}{open}{inside}{close}\n}}\n");
            let result = format_file("a.go", &source);
            assert!(result.is_ok() || count > 100, "{open:.20}: {result:?}");
        }
    }
}
