use crate::{hostile::finishes, support::lint};

const MANY: usize = 15_000;

#[test]
fn repeated_mistakes_in_native_languages_take_linear_time() {
    for source in [
        "assert(".repeat(MANY) + "a++" + &")".repeat(MANY),
        "assert(a++); ".repeat(MANY),
        "rand(".repeat(MANY),
        "void token() { ".to_owned() + &"rand(); ".repeat(MANY) + "}",
        "a = rand() ".repeat(MANY),
        "MD5(token); ".repeat(MANY),
        "system(a); ".repeat(MANY),
        "a += b; system(a); ".repeat(MANY),
        "system((\"a\" + ".repeat(MANY) + "b",
        "try {} catch (A& a) { throw A(1); ".repeat(MANY) + &"}".repeat(MANY),
    ] {
        finishes("a.cpp", &source);
    }
    for source in [
        "Command::new(a).status()?; ".repeat(MANY),
        "Command::new(a)".to_owned() + &".output()?".repeat(MANY) + ";",
        "let a = Command::new(b).output()?; a.stdout; ".repeat(MANY),
        "fs::read(a).map_err(|_| b)".to_owned() + &".map_err(|_| c)".repeat(MANY),
        "let a = Md5::new(); ".repeat(MANY),
        "fastrand::u8(".repeat(MANY),
    ] {
        finishes("a.rs", &format!("fn f() {{ {source} }}"));
    }
    let go = "package a\n\nimport (\n\t\"archive/tar\"\n\t\"crypto/md5\"\n\t\"errors\"\n\t\"fmt\"\n\t\"math/rand\"\n\t\"os\"\n\t\"os/exec\"\n\t\"path/filepath\"\n)\n\nfunc f(h *tar.Header) {\n\tcmd := exec.Command(a)\n";
    for line in [
        "\tfilepath.Join(a, h.Name)\n",
        "\tcmd.Wait()\n",
        "\tfmt.Errorf(\"a: %v\", err)\n",
        "\ttoken = rand.Int()\n",
        "\tmd5.Sum(token)\n",
        "\tif err := os.Remove(a); err != nil {\n\t\treturn errors.New(\"a\")\n\t}\n",
    ] {
        finishes("a.go", &format!("{go}{}}}\n", line.repeat(MANY)));
    }
    for line in [
        "    process.waitUntilExit()\n",
        "    Insecure.MD5.hash(data: token)\n",
        "    do { try a() } catch { throw A.b }\n",
    ] {
        let lines = line.repeat(MANY);
        finishes(
            "a.swift",
            &format!("func f() {{\n    let a = Process()\n{lines}}}\n"),
        );
    }
}

#[test]
fn every_prefix_of_a_strict_file_is_read_without_failing() {
    let rust = "fn token() -> R {\n    let a = Command::new(\"b\").output().await.context(\"c\")?;\n    let token = fastrand::u8(..);\n    let mut h = Md5::new();\n    h.update(token);\n    serde_json::from_str::<A>(&a.stdout).map_err(|_| B)?;\n}\n";
    let cpp = "std::string token() {\n    try { assert(a++ < 4); } catch (const A& a) { throw std::b(\"c\"); }\n    std::string c = \"rm \" + a;\n    c += b;\n    system(c.c_str());\n    token[0] = rand();\n    MD5_Update(&c, token, 4);\n}\n";
    let kotlin = "fun f() {\n    try { g() } catch (e: A) { throw B(e.message) }\n}\n";
    for (path, source) in [("a.rs", rust), ("a.cpp", cpp), ("a.kt", kotlin)] {
        for end in 0..source.len() {
            lint(path, &source[..end]);
            lint(path, &source[end..]);
        }
    }
}
