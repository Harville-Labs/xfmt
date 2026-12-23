use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, lint};

/// Puts statements in a function of a library.
fn in_function(imports: &[&str], body: &str) -> String {
    let imports: String = imports
        .iter()
        .map(|path| format!("import \"{path}\"\n"))
        .collect();
    format!("package a\n\n{imports}\nfunc f(a, b string, err error) error {{\n{body}\n}}\n")
}

fn fires(rule: &str, imports: &[&str], bodies: &[&str]) {
    for body in bodies {
        assert_fires("a.go", rule, &[&in_function(imports, body)]);
    }
}

fn silent(rule: &str, imports: &[&str], bodies: &[&str]) {
    for body in bodies {
        assert_silent("a.go", rule, &[&in_function(imports, body)]);
    }
}

#[test]
fn dropped_errors_are_reported() {
    let rule = "swallowed-error";
    let imports = ["encoding/json", "net/http", "net/url", "os", "strconv"];
    fires(
        rule,
        &imports,
        &[
            "if err != nil {\n}",
            "json.Unmarshal(b, &a)",
            "os.WriteFile(a, b, 0o600)",
            "defer os.Chdir(a)",
            "g, _ := os.Open(a)\ng.Close()",
            "r, _ := http.NewRequest(\"GET\", a, nil)\nr.Do()",
        ],
    );
    silent(
        rule,
        &imports,
        &[
            "if err != nil {\n\treturn err\n}",
            "if err != nil {\n} else {\n\tg()\n}",
            "_ = json.Unmarshal(b, &a)",
            "g.Close()",
            "n, _ := strconv.Atoi(a)\nreturn n",
            "u, _ := url.Parse(\"https://example.com\")\nu.Do()",
            "u, _ := url.Parse(v.String())\nu.Do()",
            "i, _ := os.Stat(a)\nif i == nil {\n\treturn nil\n}",
            "g, err := os.Open(a)",
        ],
    );
    let test = in_function(&["os"], "os.WriteFile(a, b, 0o600)");
    assert_silent("a_test.go", rule, &[&test]);
}

#[test]
fn a_function_that_returns_errors_does_not_panic_with_them() {
    let rule = "panic";
    fires(
        rule,
        &["fmt"],
        &[
            "if err != nil {\n\tpanic(err)\n}",
            "if err != nil {\n\tpanic(fmt.Sprintf(\"g: %v\", err))\n}",
        ],
    );
    silent(
        rule,
        &[],
        &[
            "panic(\"unreachable\")",
            "if debug && err != nil {\n\tpanic(err)\n}",
            "g(func() {\n\tpanic(err)\n})",
        ],
    );
    assert_silent(
        "a.go",
        rule,
        &[
            "package a\n\nfunc MustA() error {\n\tpanic(err)\n}\n",
            "package a\n\nfunc g() {\n\tpanic(err)\n}\n",
            "package main\n\nfunc main() {\n\tpanic(err)\n}\n",
        ],
    );
}

#[test]
fn unfinished_code_is_reported_unless_it_fits_an_interface() {
    let rule = "placeholder";
    fires(
        rule,
        &[],
        &["panic(\"not implemented\")", "panic(\"TODO: b\")"],
    );
    silent(
        rule,
        &[],
        &[
            "panic(\"b is not implemented on Windows\")",
            "panic(\"not implemented for read-only sets\")",
        ],
    );
    let method = "package a\n\nfunc (a *A) B() { panic(\"not implemented\") }\n";
    let other_system =
        "//go:build !amd64\n\npackage a\n\nfunc b() {\n\tpanic(\"not implemented\")\n}\n";
    let stub = "package a\n\nfunc b() { panic(\"not implemented\") }\n";
    assert_silent("a.go", rule, &[method, stub, other_system]);
}

#[test]
fn commands_built_from_values_are_reported() {
    let rule = "shell-injection";
    fires(
        rule,
        &["fmt", "os/exec"],
        &[
            "exec.Command(\"sh\", \"-c\", \"git clone \"+a)",
            "exec.Command(\"bash\", \"-c\", fmt.Sprintf(\"git clone %s\", a))",
            "c := fmt.Sprintf(\"git clone %s\", a)\nexec.CommandContext(ctx, \"sh\", \"-c\", c)",
        ],
    );
    silent(
        rule,
        &["fmt", "os/exec"],
        &[
            "exec.Command(\"git\", \"clone\", a)",
            "exec.Command(\"sh\", \"-c\", \"git status\")",
            "exec.Command(\"sh\", \"-c\", fmt.Sprintf(\"sleep %d\", n))",
            "exec.Command(\"sh\", \"-c\", \"git clone \"+shellescape.Quote(a))",
            "exec.Command(\"sh\", \"-c\", a)",
        ],
    );
}

#[test]
fn queries_built_from_values_are_reported() {
    let rule = "sql-injection";
    fires(
        rule,
        &["fmt"],
        &[
            "db.Query(\"SELECT * FROM a WHERE id = \" + b)",
            "db.QueryContext(ctx, fmt.Sprintf(\"SELECT * FROM a WHERE b = '%s'\", b))",
            "q := fmt.Sprintf(\"DELETE FROM a WHERE b = '%s'\", b)\ndb.Exec(q)",
        ],
    );
    silent(
        rule,
        &["fmt", "strconv"],
        &[
            "db.Query(\"SELECT * FROM a WHERE id = $1\", b)",
            "db.Query(fmt.Sprintf(\"SELECT * FROM %s WHERE id = $1\", table), b)",
            "db.Query(fmt.Sprintf(\"SELECT * FROM a WHERE id = %d\", n))",
            "db.Query(\"SELECT * FROM a WHERE id = \" + strconv.Itoa(n))",
        ],
    );
}

#[test]
fn other_risky_calls_are_reported() {
    fires(
        "unverified-tls",
        &["crypto/tls"],
        &[
            "c := &tls.Config{InsecureSkipVerify: true}",
            "c.InsecureSkipVerify = true",
        ],
    );
    silent(
        "unverified-tls",
        &["crypto/tls"],
        &[
            "c := &tls.Config{InsecureSkipVerify: options.Insecure}",
            "if options.Insecure {\n\tc.InsecureSkipVerify = true\n}",
            "c := &tls.Config{InsecureSkipVerify: true, VerifyConnection: g}",
        ],
    );
    fires(
        "predictable-file",
        &["os"],
        &["os.Create(\"/tmp/a.txt\")", "os.Mkdir(\"/tmp/\"+a, 0o700)"],
    );
    silent(
        "predictable-file",
        &["os"],
        &["os.CreateTemp(\"\", \"a\")", "os.Create(a)"],
    );
    let secret =
        "package a\n\nimport \"math/rand\"\n\nfunc newPassword() int {\n\treturn rand.Intn(9)\n}\n";
    assert_fires("a.go", "weak-random", &[secret]);
    let safe = [
        secret.replace("math", "crypto"),
        secret.replace("Password", "Delay"),
    ];
    assert_silent("a.go", "weak-random", &[&safe[0], &safe[1]]);
}

#[test]
fn requests_without_a_timeout_are_reported() {
    let rule = "missing-timeout";
    fires(
        rule,
        &["net/http"],
        &[
            "http.Get(a)",
            "c := &http.Client{}",
            "c := http.Client{Jar: a}",
        ],
    );
    silent(
        rule,
        &["net/http", "time"],
        &[
            "client.Get(a)",
            "c := &http.Client{Timeout: time.Second}",
            "c := &http.Client{Transport: a}",
            "c := &http.Client{}\nr, err := http.NewRequestWithContext(ctx, \"GET\", a, nil)",
        ],
    );
}

#[test]
fn defers_in_loops_are_reported() {
    let rule = "defer-in-loop";
    fires(
        rule,
        &[],
        &[
            "for _, a := range b {\n\tdefer a.Close()\n\tg(a)\n}",
            "for i := 0; i < 3; i++ {\n\tif a {\n\t\tdefer cancel()\n\t}\n}",
        ],
    );
    silent(
        rule,
        &[],
        &[
            "defer a.Close()",
            "for _, a := range b {\n\tfunc() {\n\t\tdefer a.Close()\n\t}()\n}",
            "for _, a := range b {\n\tdefer a.Close()\n\treturn nil\n}",
            "for _, a := range b {\n\tdefer a.Close()\n\tall = append(all, a)\n}",
            "for _, a := range b {\n\tdefer os.Remove(a)\n}",
        ],
    );
}

#[test]
fn mistakes_with_locks_are_reported() {
    fires("deferred-lock", &[], &["a.mu.Lock()\ndefer a.mu.Lock()"]);
    silent(
        "deferred-lock",
        &[],
        &[
            "a.mu.Lock()\ndefer a.mu.Unlock()",
            "a.mu.Unlock()\ndefer a.mu.Lock()",
        ],
    );
    fires(
        "late-wait-group",
        &[],
        &["go func() {\n\twg.Add(1)\n\tdefer wg.Done()\n}()"],
    );
    silent(
        "late-wait-group",
        &[],
        &["wg.Add(1)\ngo func() {\n\tdefer wg.Done()\n}()"],
    );
    let lock = "package a\n\nimport \"sync\"\n\ntype A struct {\n\tmu sync.Mutex\n}\n\n";
    let copies = [
        "func (a A) b() {}\n",
        "func b(a A) {}\n",
        "func b(mu sync.Mutex) {}\n",
    ];
    let copies = copies.map(|text| format!("{lock}{text}"));
    assert_fires("a.go", "copied-lock", &[&copies[0], &copies[1], &copies[2]]);
    let shares = format!("{lock}func (a *A) b(mu *sync.Mutex) {{}}\n");
    assert_silent("a.go", "copied-lock", &[&shares]);
}

#[test]
fn code_that_never_runs_is_reported() {
    fires(
        "unreachable",
        &[],
        &[
            "return nil\ng()",
            "panic(a)\nreturn nil",
            "for {\n\tbreak\n\tg()\n}",
        ],
    );
    silent(
        "unreachable",
        &["os"],
        &[
            "os.Exit(1)\nreturn nil",
            "goto end\nend:\n\treturn nil",
            "if a {\n\treturn nil\n}\ng()",
        ],
    );
    let repeated = [
        "switch a {\ncase 1:\n\tg()\ncase 1:\n\th()\n}",
        "if a {\n\tg()\n} else if b {\n\th()\n} else if a {\n\ti()\n}",
    ];
    fires("duplicate-case", &[], &repeated);
    let fine = [
        "if a() {\n\tg()\n} else if a() {\n\th()\n}",
        "switch {\ncase a:\n\tg()\ncase b:\n\th()\n}",
    ];
    silent("duplicate-case", &[], &fine);
    fires(
        "single-iteration",
        &[],
        &["for i := 0; i < 3; i++ {\n\tg(i)\n\tbreak\n}"],
    );
    silent(
        "single-iteration",
        &[],
        &[
            "for i := 0; i < 3; i++ {\n\tif a {\n\t\tcontinue\n\t}\n\tbreak\n}",
            "for {\n\tif a {\n\t\tbreak\n\t}\n\tg()\n\tbreak\n}",
        ],
    );
}

#[test]
fn conditions_that_say_nothing_are_reported() {
    fires("same-operands", &[], &["return a.b == a.b", "return w - w"]);
    silent(
        "same-operands",
        &[],
        &["return a != a", "return g() == g()", "return 1 << 1"],
    );
    fires(
        "identical-branches",
        &[],
        &["if a {\n\tg()\n} else {\n\tg()\n}"],
    );
    silent(
        "identical-branches",
        &[],
        &["if a {\n\tg()\n} else {\n\th()\n}"],
    );
    fires("empty-block", &[], &["if a {\n}"]);
    silent(
        "empty-block",
        &[],
        &["if a {\n\t// b\n}", "if a {\n} else {\n\tg()\n}"],
    );
    fires("self-assignment", &[], &["a.b = a.b"]);
    silent("self-assignment", &[], &["a.b = c.b", "a := a", "a += a"]);
    fires("nan-comparison", &["math"], &["return a == math.NaN()"]);
    silent("nan-comparison", &["math"], &["return math.IsNaN(a)"]);
    fires(
        "needless-bool",
        &[],
        &[
            "if a {\n\treturn true\n}\nreturn false",
            "if a {\n\treturn false\n} else {\n\treturn true\n}",
        ],
    );
    silent(
        "needless-bool",
        &[],
        &[
            "g()\nif a {\n\treturn true\n}\nreturn false",
            "if a {\n\treturn true\n}\nreturn true",
        ],
    );
}

#[test]
fn calls_with_the_wrong_values_are_reported() {
    fires(
        "format-arguments",
        &["fmt", "log"],
        &[
            "fmt.Printf(\"%s %d\\n\", a)",
            "return fmt.Errorf(\"a\", err)",
            "log.Fatalf(\"%s\", a, b)",
        ],
    );
    silent(
        "format-arguments",
        &["fmt"],
        &[
            "fmt.Printf(\"%5.2f%% %+v\\n\", a, b)",
            "fmt.Printf(\"%[1]d %[1]d\", a)",
            "fmt.Printf(\"%*d\", a, b)",
            "fmt.Printf(\"%d %d\", g()...)",
            "fmt.Printf(\"%d %d\", g())",
        ],
    );
    fires("bare-duration", &["time"], &["time.Sleep(10)"]);
    silent(
        "bare-duration",
        &["time"],
        &[
            "time.Sleep(10 * time.Second)",
            "time.Sleep(0)",
            "time.Sleep(d)",
        ],
    );
    fires(
        "strip-characters",
        &["strings"],
        &["return strings.TrimLeft(a, \"https://\")"],
    );
    silent(
        "strip-characters",
        &["strings"],
        &[
            "return strings.TrimPrefix(a, \"https://\")",
            "return strings.Trim(a, \"\\r\\n \")",
            "return strings.TrimLeft(a, \"abc\")",
        ],
    );
    fires("empty-format", &["fmt"], &["return fmt.Sprintf(\"a\")"]);
    silent(
        "empty-format",
        &["fmt"],
        &["return fmt.Sprintf(\"%s\", a)", "return fmt.Errorf(\"a\")"],
    );
    fires("debug", &[], &["println(a)"]);
    silent("debug", &["fmt"], &["fmt.Println(a)"]);
}

#[test]
fn a_renamed_import_is_followed() {
    let source = "package a\n\nimport web \"net/http\"\n\nfunc f() {\n\tweb.Get(\"b\")\n}\n";
    assert_eq!(lint("a.go", source), [("missing-timeout", 6)]);
    assert_eq!(lint("a.go", &source.replace("net/http", "my/http")), []);
}

#[test]
fn repetitive_or_cut_code_takes_linear_time() {
    let many = 2_000;
    let start = Instant::now();
    for body in [
        "defer a.Close()\n".repeat(many),
        format!("for {{\n{}}}", "defer a.Close()\n".repeat(many)),
        "b := &http.Client{}\n".repeat(many),
        "b.InsecureSkipVerify = true\n".repeat(many),
        format!("return {}a", "a && ".repeat(many)),
        format!("db.Query({}a)", "\"a\" + ".repeat(many)),
        format!("switch a {{\n{}}}", "case b:\n".repeat(many)),
        format!("if a {{\n}}{}", " else if a {\n}".repeat(500)),
        format!("fmt.Sprintf(\"{}\")", "%s".repeat(many)),
        "panic(\"not implemented\")\n".repeat(many),
        "return nil\n".repeat(many),
    ] {
        let source = in_function(&["crypto/tls", "fmt", "net/http"], &body);
        lint("a.go", &source);
    }
    assert!(start.elapsed() < Duration::from_secs(20));
    let body =
        "for {\n\tdefer a.Close()\n\tif b == b {\n\t\tpanic(err)\n\t}\n\tos.Open(\"/tmp/\" + a)\n}";
    let source = in_function(&["os"], body);
    for end in 0..source.len() {
        lint("a.go", &source[..end]);
    }
}

#[test]
fn a_skipped_test_needs_a_reason() {
    fires("skipped-test", &[], &["t.Skip()", "t.SkipNow()"]);
    silent("skipped-test", &[], &["t.Skip(\"needs a database\")"]);
}

#[test]
fn every_way_to_read_the_environment_is_reported() {
    let reads = [
        "os.Getenv(\"A\")",
        "os.LookupEnv(\"A\")",
        "os.Environ()",
        "os.ExpandEnv(\"$A\")",
    ];
    for read in reads {
        fires("scattered-environment", &["os"], &[&format!("a({read})\n")]);
    }
}
