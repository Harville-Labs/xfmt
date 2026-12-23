use crate::{
    fixes::{assert_fixed, assert_kept},
    support::{assert_fires, assert_rule, assert_silent, lint},
};

#[test]
fn an_unwrap_outside_tests_needs_a_reason() {
    assert_rule(
        "a.rs",
        "unwrap",
        2,
        "fn f() {\n    a.first().unwrap();\n}\n",
        "fn f() {\n    a.first().expect(\"never empty\");\n    a.lock().unwrap();\n    b.join().unwrap();\n    write!(a, \"b\").unwrap();\n    R::new(\"[a]\").unwrap();\n    \"1\".parse::<u8>().unwrap();\n    a[0..4].try_into().unwrap();\n    a.unwrap_or(b);\n}\nstatic A: LazyLock<B> = LazyLock::new(|| b().unwrap());\n",
    );
}

#[test]
fn an_unwrap_in_a_test_is_fine() {
    assert_silent(
        "a.rs",
        "unwrap",
        &[
            "#[test]\nfn f() { a().unwrap(); }\n",
            "#[tokio::test]\nasync fn f() { a().await.unwrap(); }\n",
            "#[cfg(test)]\nmod tests {\n    fn f() { a().unwrap(); }\n}\n",
            "#[cfg(all(test, unix))]\n#[allow(dead_code)]\nfn f() { a().unwrap(); }\n",
            "#![cfg(test)]\nfn f() { a().unwrap(); }\n",
        ],
    );
    for path in [
        "tests/a.rs",
        "benches/a.rs",
        "src/a_tests.rs",
        "build.rs",
        "a-e2e/src/lib.rs",
    ] {
        assert_silent(path, "unwrap", &["fn f() { a().unwrap(); }\n"]);
    }
    assert_fires(
        "a.rs",
        "unwrap",
        &[
            "#[cfg(not(test))]\nfn f() { a().unwrap(); }\n",
            "#[test]\nfn f() {}\nfn g() { a().unwrap(); }\n",
            "#[cfg(unix)]\nfn f() { a().unwrap(); }\n",
        ],
    );
}

#[test]
fn an_ignored_test_needs_a_reason() {
    assert_rule(
        "tests/a.rs",
        "skipped-test",
        2,
        "#[test]\n#[ignore]\nfn f() {}\n",
        "#[test]\n#[ignore = \"needs a microphone\"]\nfn f() {}\nfn g() { a[ignore] = 1; }\n",
    );
}

#[test]
fn a_blocking_sleep_in_async_code() {
    assert_fires(
        "a.rs",
        "blocking-sleep",
        &[
            "async fn f() { std::thread::sleep(a); }\n",
            "fn f() { g(async move { thread::sleep(a); }); }\n",
        ],
    );
    assert_silent(
        "a.rs",
        "blocking-sleep",
        &[
            "fn f() { thread::sleep(a); }\n",
            "async fn f() { tokio::time::sleep(a).await; }\n",
            "async fn f() { spawn_blocking(|| thread::sleep(a)).await; }\n",
            "async fn f() { spawn_blocking(move || { thread::sleep(a); }).await; }\n",
            "async fn f() { fn g() { thread::sleep(a); } }\n",
        ],
    );
}

#[test]
fn a_lock_held_while_waiting() {
    assert_fires(
        "a.rs",
        "lock-across-await",
        &[
            "async fn f() { let a = b.lock().unwrap(); c(&a).await; }\n",
            "async fn f() { let mut a = b.write().expect(\"c\"); if d { e().await; } }\n",
        ],
    );
    assert_silent(
        "a.rs",
        "lock-across-await",
        &[
            "async fn f() { let a = b.lock().unwrap(); drop(a); c().await; }\n",
            "async fn f() { { let a = b.lock().unwrap(); } c().await; }\n",
            "async fn f() { let a = b.lock().await; c().await; }\n",
            "async fn f() { let a = *b.lock().unwrap(); c().await; }\n",
            "async fn f() { let a = b.lock().unwrap().len(); c().await; }\n",
            "fn f() { let a = b.lock().unwrap(); g(async move { c().await; }); }\n",
        ],
    );
}

#[test]
fn a_file_that_keeps_its_old_end() {
    assert_fires(
        "a.rs",
        "missing-truncate",
        &["fn f() { OpenOptions::new().write(true).create(true).open(a) }\n"],
    );
    assert_silent(
        "a.rs",
        "missing-truncate",
        &[
            "fn f() { OpenOptions::new().write(true).create(true).truncate(false).open(a) }\n",
            "fn f() { OpenOptions::new().append(true).create(true).open(a) }\n",
            "fn f() { OpenOptions::new().write(true).create_new(true).open(a) }\n",
            "fn f() { b.write(true).create(true).open(a) }\n",
        ],
    );
}

#[test]
fn a_match_that_only_returns_the_error() {
    assert_fires(
        "a.rs",
        "question-mark",
        &[
            "fn f() { let a = match b() { Ok(c) => c, Err(e) => return Err(e) }; }\n",
            "fn f() { let a = match b() { Ok(c) => c, Err(e) => return Err(e.into()), }; }\n",
            "fn f() { let a = match b() { None => return None, Some(c) => c, }; }\n",
        ],
    );
    assert_silent(
        "a.rs",
        "question-mark",
        &[
            "fn f() { let a = match b() { Ok(c) => c, Err(e) => return Err(g(e)) }; }\n",
            "fn f() { let a = match b() { Ok(c) => c + 1, Err(e) => return Err(e) }; }\n",
            "fn f() { let a = match b() { Some(c) => c, None => return Ok(None) }; }\n",
            "const fn f() { let a = match b() { Some(c) => c, None => return None }; }\n",
            "macro_rules! a { () => { match b() { Ok(c) => c, Err(e) => return Err(e) } } }\n",
        ],
    );
}

#[test]
fn a_parameter_that_asks_for_an_owned_type() {
    assert_fires(
        "a.rs",
        "owned-parameter",
        &[
            "fn f(a: &String) {}\n",
            "fn f<'a>(b: u8, a: &'a Vec<u8>) {}\n",
            "impl A { pub fn f(&self, a: &PathBuf) {} }\n",
        ],
    );
    assert_silent(
        "a.rs",
        "owned-parameter",
        &[
            "fn f(a: &mut String, b: &[u8], c: &str) {}\n",
            "impl A for B { fn f(&self, a: &String) {} }\n",
            "trait A { fn f(&self, a: &String); }\n",
            "fn f(a: &String) {}\nfn g() { b.map(f); }\n",
            "fn f(a: &Vec<u8>) { unsafe { g(a) } }\n",
            "struct A<'a> { b: &'a String }\n",
        ],
    );
}

#[test]
fn a_static_lifetime_that_is_already_implied() {
    assert_fixed(
        "a.rs",
        &[
            (
                "const A: &'static str = \"b\";\n",
                "const A: &str = \"b\";\n",
            ),
            (
                "pub static mut A: &'static [&'static str] = &[];\n",
                "pub static mut A: &[&str] = &[];\n",
            ),
            (
                "fn f() { const A: [&'static mut u8; 0] = []; }\n",
                "fn f() { const A: [&mut u8; 0] = []; }\n",
            ),
        ],
    );
    assert_kept("a.rs", &["const A: &'static /* b */ str = \"c\";\n"]);
    assert_silent(
        "a.rs",
        "static-lifetime",
        &[
            "impl A { const B: &'static str = \"c\"; }\n",
            "impl<const N: usize> A for [T; N] where T: B { const C: &'static str = \"c\"; }\n",
            "trait A { const B: &'static str; }\n",
            "extern \"C\" { static A: &'static B; }\n",
            "macro_rules! a { () => { const A: &'static str = \"b\"; } }\n",
            "const A: fn(&'static str) = b;\n",
            "fn f() -> &'static str { \"a\" }\n",
        ],
    );
}

#[test]
fn a_loop_that_never_repeats() {
    assert_fires(
        "a.rs",
        "single-iteration",
        &[
            "fn f() { for a in b { g(a); return a; } }\n",
            "fn f() { while a() { b(); break; } }\n",
        ],
    );
    assert_silent(
        "a.rs",
        "single-iteration",
        &[
            "fn f() { for a in b { if a { continue; } return a; } }\n",
            "fn f() { for a in b { if a { return a; } } }\n",
            "fn f() { loop { g(); break; } }\n",
            "fn f() { for a in b { while c { d(); } } return e; }\n",
        ],
    );
}

#[test]
fn branches_that_do_the_same() {
    assert_fires(
        "a.rs",
        "identical-branches",
        &["fn f() { if a { b(); } else { b(); } }\n"],
    );
    assert_silent(
        "a.rs",
        "identical-branches",
        &[
            "fn f() { if a { b(1); } else { b(2); } }\n",
            "fn f() { if a { b(\"c\"); } else { b(\"d\"); } }\n",
            "fn f() { if let A(b) = c { b } else { b } }\n",
            "fn f() { if a { b(); } else { /* later */ b(); } }\n",
            "fn f() { if a {} else {} }\n",
        ],
    );
}

#[test]
fn a_condition_that_an_earlier_branch_has() {
    assert_fires(
        "a.rs",
        "duplicate-case",
        &[
            "fn f() { if a.b == 1 { c(); } else if a.b == 1 { d(); } }\n",
            "fn f() { if a { c(); } else if b { d(); } else if a { e(); } }\n",
        ],
    );
    assert_silent(
        "a.rs",
        "duplicate-case",
        &[
            "fn f() { if a { c(); } else if b { d(); } }\n",
            "fn f() { if a() { c(); } else if a() { d(); } }\n",
            "fn f() { if let A(b) = c { b(); } else if let A(b) = c { d(); } }\n",
        ],
    );
}

#[test]
fn operands_that_are_the_same() {
    assert_fires(
        "a.rs",
        "same-operands",
        &[
            "fn f() { if a.b == a.b { c(); } }\n",
            "fn f() { g(a <= a); }\n",
            "fn f() { if a.b && a.b { c(); } }\n",
        ],
    );
    assert_silent(
        "a.rs",
        "same-operands",
        &[
            "fn f() { if a != a { nan(); } }\n",
            "fn f() { if a.b == c.b { d(); } }\n",
            "fn f() { if a.b == a.b.c { d(); } }\n",
            "fn f() { if a() == a() { d(); } }\n",
            "#[test]\nfn f() { assert!(a.b == a.b); }\n",
        ],
    );
}

#[test]
fn every_prefix_of_a_rust_file_is_read_without_failing() {
    let source = "#![cfg(test)]\n#[cfg(not(test))]\nasync fn f<'a>(a: &'a Vec<u8>, b: &String) { let c = d.lock().unwrap(); e.await; thread::sleep(1); let g = match h { Ok(i) => i, Err(j) => return Err(j.into()), }; OpenOptions::new().write(true).create(true); }\nstatic mut K: &'static [&'static str] = &[]; for l in m { if a.b == a.b { n } else if a.b { n } else { n } return 1; }\n";
    for end in 0..source.len() {
        lint("a.rs", &source[..end]);
        lint("a.rs", &source[end..]);
    }
}
