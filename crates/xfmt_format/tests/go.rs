#![allow(clippy::unwrap_used)]

mod common;

use common::file_formats;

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
