use crate::support::{assert_fires, assert_only, assert_silent, lint};

#[test]
fn only_real_comments_are_reported() {
    let source = "#!/bin/sh\na ${b#c} $# <<D\n# e\nD\nf \"$(\n  # g\n  h\n)\" 'i # j' # k\n";
    assert_eq!(lint("a.sh", source), [("comment", 6), ("comment", 8)]);
}

#[test]
fn arguments_that_can_split_are_quoted() {
    let rule = "unquoted-variable";
    assert_fires(
        "a.sh",
        rule,
        &[
            "a $@\n",
            "b=(c d)\na ${b[@]}\n",
            "for a in $*; do b; done\n",
            "a $1\n",
            "a $b/c\n",
            "cd $a\n",
            "a=$(b)\nrm -f $a\n",
            "if [ $a = b ]; then c; fi\n",
            "test -n $a\n",
            "a \"$(b $1)\"\n",
        ],
    );
    assert_silent(
        "a.sh",
        rule,
        &[
            "a \"$@\" \"$1\" \"$b/c\"\n",
            "a $b $c\n",
            "echo $1 $@\n",
            "exit $1\n",
            "a=b\nc $a/d\n",
            "a=1\nif [ $a = 1 ]; then b; fi\n",
            "[ $# = 1 ]\n",
            "[ $a -gt 1 ]\n",
            "[[ $a = b ]]\n",
            "rm $files\n",
            "a=$1\nb=($c)\n",
            "case $1 in b) c ;; esac\n",
            "a >$1\n",
            "a=$(b)\nfor c in ${a[*]}; do d; done\n",
        ],
    );
}

#[test]
fn an_empty_variable_never_deletes_the_root() {
    let rule = "unsafe-delete";
    assert_fires(
        "a.sh",
        rule,
        &[
            "rm -rf \"$a/\"\n",
            "rm -rf \"$a\"/*\n",
            "rm -rf \"$a/usr\"\n",
            "rm \"${a}/\"*\n",
        ],
    );
    assert_silent(
        "a.sh",
        rule,
        &[
            "rm -rf \"${a:?}/\"\n",
            "rm -rf \"$a/b\"\n",
            "a=b\nrm -rf \"$a/\"\n",
            "rm -rf \"$a\"\n",
        ],
    );
}

#[test]
fn a_script_stops_if_it_cannot_change_folder() {
    let rule = "unchecked-cd";
    let fine =
        "#!/bin/sh\ncd a || exit 1\nif cd b; then c; fi\ncd \"$(dirname \"$0\")\"\ncd ..\ncd d\n";
    assert_only("a.sh", rule, 2, "#!/bin/sh\ncd a\nb\n", fine);
    assert_fires("a.sh", rule, &["#!/bin/sh\ncd a\nif b; then c; fi\n"]);
    assert_silent(
        "a.sh",
        rule,
        &[
            "#!/bin/sh\nset -eu\ncd a\nb\n",
            "#!/bin/sh -e\ncd a\nb\n",
            "cd a\nb\n",
        ],
    );
}

#[test]
fn a_declaration_does_not_hide_a_failure() {
    let rule = "masked-failure";
    let fine = "set -e\nlocal a\na=$(b)\nlocal c=$(date) d=$(e || true) f=$((1 + 2)) g=$1\n";
    assert_only("a.sh", rule, 2, "set -e\nlocal a=$(b)\n", fine);
    assert_only(
        "a.sh",
        rule,
        2,
        "set -e\nexport a=\"$(b)\"\n",
        "local a=$(b)\n",
    );
}

#[test]
fn lines_are_read_with_their_backslashes() {
    let fine = "while IFS= read -r a; do b \"$a\"; done\nread b\n";
    assert_only(
        "a.sh",
        "raw-read",
        2,
        "a |\n  while read b; do c \"$b\"; done\n",
        fine,
    );
}

#[test]
fn a_script_for_sh_uses_only_what_sh_has() {
    let rule = "bash-in-sh";
    for bash in [
        "[[ a ]]",
        "a=(b)",
        "function a { b; }",
        "a <<<b",
        "a &>b",
        "a <(b)",
        "source a",
        "[ a == b ]",
    ] {
        assert_fires("a.sh", rule, &[&format!("#!/bin/sh\n{bash}\n")]);
        assert_silent(
            "a.sh",
            rule,
            &[&format!("#!/bin/bash\n{bash}\n"), &format!("{bash}\n")],
        );
    }
    assert_silent(
        "a.sh",
        rule,
        &["#!/bin/sh\nif [ -n \"$BASH_VERSION\" ]; then source a; fi\n"],
    );
}

#[test]
fn a_variable_is_read_somewhere() {
    let rule = "unused-variable";
    assert_fires(
        "a.sh",
        rule,
        &[
            "#!/bin/sh\na=1\nb\n",
            "f() {\n  local a=1\n}\n",
            "#!/bin/sh\na=1\na=2\n",
        ],
    );
    assert_silent(
        "a.sh",
        rule,
        &[
            "a=1\n",
            "#!/bin/sh\na=1\nb \"$a\"\n",
            "#!/bin/sh\nexport a=1\n",
            "#!/bin/sh\na=1 b\n",
            "#!/bin/sh\nPATH=a\n_a=1\n",
            "#!/bin/sh\na=1\n. b\n",
            "#!/bin/bash\na=1\nb=${!c}\n",
            "#!/bin/sh\nwhile read -r a; do b; done\nfor c in 1 2; do d; done\n",
            "f() {\n  local -n a=$1\n  a=2\n}\n",
        ],
    );
}

#[test]
fn code_after_an_exit_and_repeated_patterns_never_run() {
    let fine = "#!/bin/sh\nif a; then exit 1; fi\nb || exit\nc && return 1\nd\nexit 0\n";
    assert_only("a.sh", "unreachable", 3, "a\nexit 1\nb\nc\n", fine);
    let fine = "case $1 in\na | b) c ;;\nd) case $2 in a) e ;; esac ;;\nesac\n";
    let broken = "case $1 in\na | b) c ;;\nb) d ;;\nesac\n";
    assert_only("a.sh", "duplicate-case", 3, broken, fine);
}

#[test]
fn the_output_of_a_command_is_quoted_where_it_can_split() {
    let rule = "unquoted-variable";
    let bad = [
        "cp $(a b) c\n",
        "cd $(dirname $0)/..\n",
        "[ $(a) = b ]\n",
        "[ -n $(a) ]\n",
    ];
    assert_fires("a.sh", rule, &bad);
    let good = [
        "cp \"$(a b)\" c\n",
        "kill $(a)\n",
        "[ $(uname) = b ]\n",
        "cp $((1 + 2)) c\n",
    ];
    assert_silent("a.sh", rule, &good);
}

#[test]
fn a_trap_reads_its_values_when_it_runs() {
    let rule = "early-expansion";
    let bad = ["trap \"exit $?\" EXIT\n", "trap \"rm $a\" EXIT\na=$(b)\n"];
    assert_fires("a.sh", rule, &bad);
    let good = [
        "trap 'exit $?' EXIT\n",
        "trap \"exit \\$?\" EXIT\n",
        "a=$(b)\ntrap \"rm $a\" EXIT\n",
        "f() {\n  trap \"rm $a\" EXIT\n}\na=$(b)\n",
    ];
    assert_silent("a.sh", rule, &good);
}

#[test]
fn a_status_is_read_before_another_command_replaces_it() {
    let rule = "lost-status";
    let bad = [
        "a\necho b\nif [ $? -ne 0 ]; then c; fi\n",
        "a; printf b; [[ $? = 0 ]]\n",
    ];
    assert_fires("a.sh", rule, &bad);
    let good = [
        "a\nif [ $? -ne 0 ]; then b; fi\n",
        "a && echo b\nif [ $? -ne 0 ]; then c; fi\n",
        "echo b >c\nif [ $? -ne 0 ]; then d; fi\n",
        "echo a\nexit $?\n",
    ];
    assert_silent("a.sh", rule, &good);
}

#[test]
fn a_value_is_not_a_format() {
    let rule = "format-arguments";
    let bad = ["printf \"$1\\n\"\n", "a=$(b)\nprintf \"c $a\"\n"];
    assert_fires("a.sh", rule, &bad);
    let good = [
        "printf '%s\\n' \"$1\"\n",
        "red='\\033[31m'\nprintf \"${red}a\"\n",
        "a=$(b)\nprintf \"$a\" c\n",
        "printf \"$0 a\"\n",
    ];
    assert_silent("a.sh", rule, &good);
}

#[test]
fn a_misspelled_variable_is_reported() {
    let rule = "undefined-name";
    let bad = [
        "#!/bin/sh\nname=$1\na \"$nmae\"\n",
        "#!/bin/sh\nname=$1\na \"$names\"\n",
    ];
    assert_fires("a.sh", rule, &bad);
    let good = [
        "name=$1\na \"$nmae\"\n",
        "#!/bin/sh\n. b\nname=$1\na \"$nmae\"\n",
        "#!/bin/sh\nname=$1\na \"${nmae:-b}\"\n",
        "#!/bin/sh\nname=$1\na '$nmae'\n",
        "#!/bin/sh\nname=$1\na \"$other\"\n",
    ];
    assert_silent("a.sh", rule, &good);
}
