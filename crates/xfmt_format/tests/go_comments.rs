#![allow(clippy::unwrap_used)]

mod common;

use common::file_formats;

/// The expected texts are what gofmt writes.
#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.go", source, expected);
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
