use crate::support::{assert_fires, assert_silent};

fn go(imports: &str, body: &str) -> String {
    format!("package a\n\nimport (\n{imports})\n\n{body}\n")
}

#[test]
fn a_token_in_go_is_not_made_by_math_rand() {
    let rule = "weak-random";
    let wrap = |body| go("\t\"math/rand\"\n", body);
    let broken = [
        "func f() int {\n\ttoken := rand.Int()\n\treturn token\n}",
        "func f(user *User) {\n\tuser.ResetToken = fmt.Sprint(rand.Int())\n}",
        "func f(password []byte) {\n\tpassword[0] = letters[rand.Intn(4)]\n}",
        "func newToken() int {\n\treturn rand.Int()\n}",
    ]
    .map(wrap);
    assert_fires("a.go", rule, &broken.each_ref().map(String::as_str));
    let fine = ["func f() int {\n\tdelay := rand.Int()\n\treturn delay\n}"].map(wrap);
    assert_silent(
        "a.go",
        rule,
        &[&fine[0], &broken[0].replace("math/", "crypto/")],
    );
    assert_silent("a_test.go", rule, &[&broken[0]]);
}

#[test]
fn a_token_in_c_or_rust_is_not_made_by_a_predictable_generator() {
    let rule = "weak-random";
    assert_fires(
        "a.c",
        rule,
        &[
            "void f(char *token) {\n    token[0] = letters[rand() % 4];\n}\n",
            "void make_token(char *out) {\n    out[0] = letters[random() % 4];\n}\n",
        ],
    );
    assert_fires(
        "a.cpp",
        rule,
        &[
            "std::string makeToken() {\n    std::mt19937 generator(1);\n    return pick(generator);\n}\n",
        ],
    );
    assert_silent(
        "a.c",
        rule,
        &[
            "int f(int n) {\n    int delay = rand() % 4;\n    if (n) { delay = rand(); }\n    return delay;\n}\n",
        ],
    );
    assert_fires(
        "a.rs",
        rule,
        &[
            "fn f() {\n    let token: String = pick(fastrand::u64(..));\n}\n",
            "fn reset_token() -> u64 {\n    SmallRng::from_os_rng().random()\n}\n",
        ],
    );
    assert_silent(
        "a.rs",
        rule,
        &[
            "fn f() {\n    let token: u64 = rand::random();\n}\n",
            "fn f() {\n    let delay = fastrand::u64(..);\n}\n",
        ],
    );
}

#[test]
fn a_secret_is_not_hashed_with_md5_or_sha_1() {
    let rule = "weak-hash";
    let wrap = |body| {
        go(
            "\t\"crypto\"\n\t\"crypto/md5\"\n\t\"crypto/rsa\"\n\t\"crypto/sha1\"\n\t\"io\"\n",
            body,
        )
    };
    let broken = [
        "func f(password string) [16]byte {\n\treturn md5.Sum([]byte(password))\n}",
        "func f(user User) {\n\th := sha1.New()\n\th.Write([]byte(user.APIKey))\n}",
        "func f(token string) {\n\th := sha1.New()\n\tio.WriteString(h, token)\n}",
        "func hashPassword(text string) [16]byte {\n\treturn md5.Sum([]byte(text))\n}",
        "func f(sum []byte) {\n\trsa.SignPKCS1v15(rand.Reader, key, crypto.SHA1, sum)\n}",
    ]
    .map(wrap);
    assert_fires("a.go", rule, &broken.each_ref().map(String::as_str));
    let fine = [
        "func f(data []byte) [16]byte {\n\treturn md5.Sum(data)\n}",
        "func f(secret, body []byte) {\n\tm := hmac.New(sha1.New, secret)\n\tm.Write(body)\n}",
        "func f(password string) {\n\tsum := sha1.Sum([]byte(password))\n\tget(\"https://api.pwnedpasswords.com/range/\", sum)\n}",
    ]
    .map(wrap);
    assert_silent("a.go", rule, &fine.each_ref().map(String::as_str));
    assert_fires(
        "a.rs",
        rule,
        &[
            "fn f(password: &str) {\n    let hash = md5::compute(password.as_bytes());\n}\n",
            "fn f(user: &User) {\n    let hash = Sha1::digest(user.password.as_bytes());\n}\n",
            "fn f(token: &str) {\n    let mut hasher = Md5::new();\n    hasher.update(token);\n}\n",
        ],
    );
    assert_silent(
        "a.rs",
        rule,
        &[
            "fn f(file: &[u8], password: &str) {\n    let hash = Sha1::digest(file);\n    let mut hasher = Sha1::new();\n    hasher.update(file);\n    let key = argon2(password);\n}\n",
        ],
    );
    assert_fires(
        "a.c",
        rule,
        &[
            "void f(const char *password) {\n    MD5((unsigned char *)password, strlen(password), out);\n}\n",
            "void f(SHA_CTX *c, const char *token) {\n    SHA1_Update(c, token, 16);\n}\n",
        ],
    );
    assert_silent(
        "a.c",
        rule,
        &[
            "void SHA1(const char *password);\nvoid f(const char *file) {\n    MD5(file, 4, out);\n}\n",
        ],
    );
    assert_fires(
        "a.swift",
        rule,
        &[
            "func f(password: String) {\n    let hash = Insecure.MD5.hash(data: Data(password.utf8))\n}\n",
            "func hashPassword(_ text: String) {\n    let hash = Insecure.SHA1.hash(data: Data(text.utf8))\n}\n",
        ],
    );
    assert_silent(
        "a.swift",
        rule,
        &[
            "func f(file: Data) {\n    let hash = Insecure.MD5.hash(data: file)\n    let token = Int.random(in: 0..<4)\n}\n",
        ],
    );
}

#[test]
fn an_archive_in_go_stays_in_its_folder() {
    let rule = "unsafe-extract";
    let wrap = |body| {
        go(
            "\t\"archive/tar\"\n\t\"archive/zip\"\n\t\"os\"\n\t\"path/filepath\"\n",
            body,
        )
    };
    let broken = [
        "func f(r *tar.Reader, dir string) {\n\theader, err := r.Next()\n\tpath := filepath.Join(dir, header.Name)\n}",
        "func f(r *zip.Reader, dir string) {\n\tfor _, file := range r.File {\n\t\tpath := filepath.Join(dir, filepath.Clean(file.Name))\n\t}\n}",
        "func f(file *zip.File) {\n\tos.Create(file.Name)\n}",
        "func f(file *zip.File, dir string) {\n\tname := file.Name\n\tpath := filepath.Join(dir, name)\n}",
    ]
    .map(wrap);
    assert_fires("a.go", rule, &broken.each_ref().map(String::as_str));
    let fine = [
        "func f(file *zip.File, dir string) {\n\tif !filepath.IsLocal(file.Name) {\n\t\treturn\n\t}\n\tpath := filepath.Join(dir, file.Name)\n}",
        "func f(file *zip.File, dir string) {\n\tpath := filepath.Join(dir, file.Name)\n\tif !strings.HasPrefix(path, dir) {\n\t\treturn\n\t}\n}",
        "func f(config Config, dir string) {\n\tpath := filepath.Join(dir, config.Name)\n}",
    ]
    .map(wrap);
    assert_silent("a.go", rule, &fine.each_ref().map(String::as_str));
}

#[test]
fn a_shell_command_in_c_is_not_built_from_a_value() {
    let rule = "shell-injection";
    assert_fires(
        "a.c",
        rule,
        &[
            "void f(const char *path) {\n    char cmd[99];\n    snprintf(cmd, 99, \"rm %s\", path);\n    system(cmd);\n}\n",
            "void f(const char *path) {\n    char cmd[99] = \"rm \";\n    strcat(cmd, path);\n    strcat(cmd, \" &\");\n    popen(cmd, \"r\");\n}\n",
        ],
    );
    assert_fires(
        "a.cpp",
        rule,
        &[
            "void f(const std::string& path) {\n    system((\"rm \" + path).c_str());\n}\n",
            "void f(const std::string& path) {\n    std::string cmd = \"rm \" + path;\n    std::system(cmd.c_str());\n}\n",
            "void f(const std::string& path) {\n    std::string cmd = \"rm \";\n    cmd += path;\n    system(cmd.c_str());\n}\n",
            "void f(const std::string& path) {\n    system(std::format(\"rm {}\", path).c_str());\n}\n",
        ],
    );
    assert_silent(
        "a.c",
        rule,
        &[
            "void f(int n) {\n    char cmd[99];\n    snprintf(cmd, 99, \"kill %d\", n);\n    system(cmd);\n}\n",
            "void f(void) {\n    system(\"clear\");\n    system(\"cp \" SOURCE \" /tmp\");\n}\n",
            "void f(const char *command) {\n    system(command);\n}\n",
            "void f(void) {\n    char cmd[99] = \"ls\";\n    strcat(cmd, \" -l\");\n    system(cmd);\n}\n",
        ],
    );
    assert_silent(
        "a.cpp",
        rule,
        &[
            "void f(int n) {\n    system((\"kill \" + std::to_string(n)).c_str());\n}\n",
            "void f(const std::string& path) {\n    system((\"rm \" + shellQuote(path)).c_str());\n}\n",
        ],
    );
}
