use crate::support::{assert_fires, assert_silent};

const RULE: &str = "lost-cause";

fn go(body: &str) -> String {
    format!(
        "package a\n\nimport (\n\t\"errors\"\n\t\"fmt\"\n\t\"os\"\n\t\"strconv\"\n)\n\nfunc f(path string) error {{\n{body}\n}}\n"
    )
}

#[test]
fn an_error_in_go_is_wrapped_and_not_copied() {
    let broken = [
        "\terr := os.Remove(path)\n\treturn fmt.Errorf(\"remove %s: %v\", path, err)",
        "\terr := os.Remove(path)\n\treturn fmt.Errorf(\"remove: %s\", err)",
        "\tif readErr := os.Remove(path); readErr != nil {\n\t\treturn fmt.Errorf(\"remove: %+v\", readErr)\n\t}\n\treturn nil",
    ]
    .map(go);
    assert_fires("a.go", RULE, &broken.each_ref().map(String::as_str));
    let fine = [
        "\terr := os.Remove(path)\n\treturn fmt.Errorf(\"remove %s: %w\", path, err)",
        "\terr := os.Remove(path)\n\treturn fmt.Errorf(\"%w: %v\", errGone, err)",
        "\terr := os.Remove(path)\n\treturn fmt.Errorf(\"remove: %s\", err.Error())",
        "\terr := os.Remove(path)\n\tlog.Printf(\"remove: %v\", err)\n\treturn nil",
        "\treturn fmt.Errorf(\"no file %v\", path)",
        "\tn, err := hash.Write(data)\n\tif n != 4 {\n\t\treturn fmt.Errorf(\"wrote %d: %v\", n, err)\n\t}\n\treturn nil",
    ]
    .map(go);
    assert_silent("a.go", RULE, &fine.each_ref().map(String::as_str));
    assert_silent("a_test.go", RULE, &[&broken[0]]);
}

#[test]
fn an_error_in_go_is_not_replaced_by_a_plain_text() {
    let broken = [
        "\tif err := os.Remove(path); err != nil {\n\t\treturn errors.New(\"remove failed\")\n\t}\n\treturn nil",
        "\terr := os.Remove(path)\n\tif err != nil {\n\t\treturn fmt.Errorf(\"can't remove %s\", path)\n\t}\n\treturn nil",
    ]
    .map(go);
    assert_fires("a.go", RULE, &broken.each_ref().map(String::as_str));
    let fine = [
        "\tif err := os.Remove(path); err != nil {\n\t\treturn errGone\n\t}\n\treturn nil",
        "\tif err := os.Remove(path); err != nil {\n\t\treturn fmt.Errorf(\"%w: %s\", errGone, path)\n\t}\n\treturn nil",
        "\tif err := os.Remove(path); err != nil {\n\t\tlog.Print(err)\n\t\treturn errors.New(\"remove failed\")\n\t}\n\treturn nil",
        "\tkey, err := parseKey(path)\n\tif err != nil {\n\t\treturn errors.New(\"invalid key\")\n\t}\n\treturn nil",
        "\t_, err := strconv.Atoi(path)\n\tif err != nil {\n\t\treturn errors.New(\"the port must be a number\")\n\t}\n\treturn nil",
        "\tif _, err := os.Stat(path); err != nil {\n\t\treturn errors.New(\"there is no config\")\n\t}\n\treturn nil",
        "\tif path == \"\" {\n\t\treturn errors.New(\"no path\")\n\t}\n\treturn nil",
    ]
    .map(go);
    assert_silent("a.go", RULE, &fine.each_ref().map(String::as_str));
}

#[test]
fn an_error_in_rust_that_says_what_failed_is_kept() {
    let broken = [
        "fn f() -> R {\n    fs::read(path).map_err(|_| Error::Read)?;\n}\n",
        "fn f() -> R {\n    let a = std::fs::read_to_string(path)\n        .map_err(|_error| anyhow!(\"no config\"))?;\n}\n",
        "fn f() -> R {\n    let a = serde_json::from_str::<Vec<A>>(text).map_err(|_| Error::Config)?;\n}\n",
        "async fn f() -> R {\n    let a = TcpStream::connect(to).await.map_err(|_| Error::Closed)?;\n}\n",
        "fn f() -> R {\n    let a = Command::new(\"git\").output().map_err(|_| Error::Git)?;\n}\n",
    ];
    assert_fires("a.rs", RULE, &broken);
    assert_silent(
        "a.rs",
        RULE,
        &[
            "fn f() -> R {\n    fs::read(path).map_err(|error| Error::Read(error))?;\n}\n",
            "fn f() -> R {\n    let a = text.parse().map_err(|_| Error::Number)?;\n}\n",
            "fn f() -> R {\n    let a: [u8; 4] = bytes.try_into().map_err(|_| Error::Length)?;\n}\n",
            "fn f() -> R {\n    key.verify(text).map_err(|_| Error::Signature)?;\n}\n",
            "fn f() -> R {\n    let a = serde_json::to_vec(a).map_err(|_| Error::Config)?;\n}\n",
            "#[cfg(test)]\nmod tests {\n    fn f() -> R {\n        fs::read(path).map_err(|_| Error::Read)?;\n    }\n}\n",
        ],
    );
}

#[test]
fn a_caught_error_in_swift_is_passed_on() {
    let wrap = |body: &str| {
        format!("func f() throws {{\n    do {{\n        try save()\n    }} {body}\n}}\n")
    };
    let broken = [
        "catch {\n        throw SaveError.failed\n    }",
        "catch let problem {\n        clean()\n        throw SaveError.failed\n    }",
    ]
    .map(wrap);
    assert_fires("a.swift", RULE, &broken.each_ref().map(String::as_str));
    let fine = [
        "catch {\n        throw SaveError.failed(error)\n    }",
        "catch {\n        throw SaveError.failed(\"save: \\(error)\")\n    }",
        "catch {\n        logger.error(\"\\(error)\")\n        throw SaveError.failed\n    }",
        "catch StoreError.full {\n        throw SaveError.failed\n    }",
        "catch let problem {\n        throw problem\n    }",
    ]
    .map(wrap);
    assert_silent("a.swift", RULE, &fine.each_ref().map(String::as_str));
    let opened = broken[0].replace("save()", "AES.GCM.open(box, using: key)");
    assert_silent("a.swift", RULE, &[&opened]);
    assert_silent("Tests/a.swift", RULE, &[&broken[0]]);
}

#[test]
fn a_caught_exception_becomes_the_cause_of_the_new_one() {
    let broken = "class A {\n    void f() {\n        try { g(); } catch (IOException e) { throw new LoadException(\"load\"); }\n    }\n}\n";
    let text = "class A {\n    void f() {\n        try { g(); } catch (IOException e) { throw new LoadException(e.getMessage()); }\n    }\n}\n";
    assert_fires("A.java", RULE, &[broken, text]);
    assert_fires("a.cs", RULE, &[broken, text]);
    assert_fires(
        "a.kt",
        RULE,
        &[
            "fun f() {\n    try { g() } catch (e: IOException) { throw LoadException(\"load\") }\n}\n",
            "fun f() {\n    try { g() } catch (e: IOException) { throw LoadException(\"load ${1}\", null) }\n}\n",
        ],
    );
    assert_fires(
        "a.cpp",
        RULE,
        &[
            "void f() {\n    try { g(); } catch (const std::exception& e) { throw std::runtime_error(\"load\"); }\n}\n",
        ],
    );
    let fine = "class A {\n    void f() {\n        try { g(); } catch (IOException e) { throw new LoadException(\"load\", e); }\n        try { g(); } catch (IOException e) { throw e; }\n        try { g(); } catch (InvocationTargetException e) { throw new LoadException(e.getCause()); }\n    }\n}\n";
    assert_silent("A.java", RULE, &[fine]);
    assert_silent("src/test/ATest.java", RULE, &[broken]);
    assert_silent(
        "a.cs",
        RULE,
        &[
            fine,
            "class A {\n    void F() {\n        try { G(); } catch (Exception) { throw; }\n    }\n}\n",
        ],
    );
    assert_silent(
        "a.kt",
        RULE,
        &[
            "fun f() {\n    try { g() } catch (e: IOException) { throw LoadException(\"load\", e) }\n}\n",
        ],
    );
    assert_silent(
        "a.cpp",
        RULE,
        &[
            "void f() {\n    try { g(); } catch (const std::exception& e) { throw std::runtime_error(std::string(\"load: \") + e.what()); }\n    try { g(); } catch (...) { throw Error(\"load\"); }\n    try { g(); } catch (const Error& e) { throw; }\n}\n",
        ],
    );
}
