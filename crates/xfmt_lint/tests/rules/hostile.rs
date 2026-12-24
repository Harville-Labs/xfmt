use std::time::{Duration, Instant};

use xfmt_lint::Linter;

use crate::{
    fixes::fixed,
    support::{findings, findings_of, lint},
};

const LIMIT: Duration = Duration::from_secs(5);

pub fn finishes(path: &str, source: &str) {
    let start = Instant::now();
    findings(path, source);
    let taken = start.elapsed();
    assert!(taken < LIMIT, "{path} took {taken:?}: {}", &source[..40]);
}

#[test]
fn deep_or_repetitive_python_takes_linear_time_and_no_stack() {
    let many = 30_000;
    for source in [
        format!("x = {}{}\n", "(".repeat(many), ")".repeat(many)),
        format!("x = {}\n", "[".repeat(many)),
        format!("x = {}1\n", "lambda: ".repeat(many)),
        format!("x = {}1{}\n", "[y for y in ".repeat(many), "]".repeat(many)),
        format!("x = {}1\n", "not ".repeat(many)),
        format!("x = {}1{}\n", "not (".repeat(many), ")".repeat(many)),
        format!("x = f\"{}\"\n", "{x:".repeat(many)),
        format!("x = f\"{}\"\n", "{f'".repeat(many)),
        format!("try:\n x = 1\n{}", "except Exception: x = 1\n".repeat(many)),
        format!("def f():\n{}", " x = 1\n".repeat(many)),
        format!("x = {{{}}}\n", "1: 1, ".repeat(many)),
        format!("x = {}a\n", "a and ".repeat(many)),
        format!("x = {}a\n", "a == ".repeat(many)),
        format!("x = a{0} == a{0}\n", ".b".repeat(many)),
        format!("x = {}1{}\n", "'{}'.format(".repeat(many), ")".repeat(many)),
        format!("x = {}1{}\n", "'%s' % (".repeat(many), ",)".repeat(many)),
        format!("x = '{}' % (a, b)\n", "%s".repeat(many)),
        format!("x = '{}'.format(a, b)\n", "{".repeat(many)),
        format!("print('{}')\n", "{a}".repeat(many)),
        format!("print('{}')\n", "{".repeat(many)),
        format!("if a:\n x\n{}", "elif b: x\n".repeat(many)),
        format!("if a:\n x\n{}", "elif a: x\n".repeat(many)),
        format!("if {}b: x\n", "a or ".repeat(many)),
        format!("try:\n x = 1\n{}", "except A: raise\n".repeat(many)),
        format!("for a in b:\n{}", " b.remove(a)\n".repeat(many)),
        format!("for a in b:\n{}", " c.append(lambda: a)\n".repeat(many)),
        format!("x = {}", "c.append(lambda: ".repeat(many)),
        format!("x = {}", "a.load(open(".repeat(many)),
        format!("x = a.dump({}open(b))\n", "open(a), ".repeat(many)),
        format!("{}\n", "x = ".repeat(many) + "1"),
        "if x:\n".to_owned()
            + &(1..1500)
                .map(|depth| " ".repeat(depth) + "class x:\n")
                .collect::<String>(),
    ] {
        finishes("a.py", &source);
    }
}

#[test]
fn repetitive_python_takes_linear_time_in_strict_rules() {
    let many = 30_000;
    let few = 5000;
    for source in [
        format!("x = {}1{}\n", "zip(a, ".repeat(many), ")".repeat(many)),
        format!("x = {}1{}\n", "zip(".repeat(many), ", a)".repeat(many)),
        "subprocess.run(a)\n".repeat(many),
        "a = subprocess.run(b)\n".repeat(many),
        "a.stdout = subprocess.run(b)\n".repeat(few),
        "subprocess.run(a, shell=True)\n".repeat(few),
        format!(
            "subprocess.run({}, shell=True)\n",
            "[".repeat(few) + &"]".repeat(few)
        ),
        "import tarfile\n".to_owned() + &"tar.extract(a)\n".repeat(many),
        "a = md5(password)\n".repeat(many),
        "a = hashlib.md5(password)\n".repeat(few),
        "a = pickle.load(b)\n".repeat(few),
        "a = random.choice(b)\n".repeat(few),
        format!("x = {}\n", "a.b(".repeat(many) + &")".repeat(many)),
        format!(
            "from __future__ import annotations\nfrom typing import Optional\na: {}int{}\n",
            "Optional[".repeat(many),
            "]".repeat(many)
        ),
        format!(
            "from __future__ import annotations\nfrom typing import Union\na: Union[{}]\n",
            "int, ".repeat(many)
        ),
        format!(
            "try:\n  a\nexcept Exception:\n{}",
            "  raise A(b)\n".repeat(many)
        ),
        format!(
            "try:\n  a\nexcept Exception: {}\n",
            "if a: ".repeat(few) + &"raise A(b); ".repeat(few)
        ),
        "assert a\n".repeat(many),
        format!("assert {}\n", "a and ".repeat(many)),
    ] {
        finishes("a.py", &source);
    }
}

#[test]
fn every_prefix_of_a_file_is_read_without_failing() {
    let source = "@a\nasync def f[T: int](x: 'A' = {1: 2}, *y, **z) -> B:\n    try:\n        return f\"{x!r:>{y}} {{\" is not None\n    except (A, B) as e:\n        match e:\n            case {'a': [b, *c]} if d: pass\n    finally:\n        from a.b import (c as d, e)\nimport g.h, i as j; del j\n__all__ += ['x']\n";
    let mistakes = "for a in b.keys():\n    if a and a or 'c':\n        del b[a]\n    elif a.b == a.b: c.append(lambda x: a)\nasync def f(a):\n    try: requests.get(a)\n    except (A, B) as e: raise e\n    print('{a}'); ValueError('b'); raise 'c'\n    logger.info('a %s', b, c)\n    json.dump(a, open(b).read().lstrip('data:'))\n    return '%s %s' % (a,) + '{0} {b}'.format(a, c=1)\n";
    let strict = "from __future__ import annotations\nfrom typing import Optional, Union\nimport typing as t\nimport functools, tarfile\na: Optional[t.Union[int, str,]] = zip(b, b[1:])\nclass A:\n    @functools.cache\n    def f(self, *a: Union[A.B | None, int]):\n        with tarfile.open(a) as b: b.extractall(c)\n        try: d = subprocess.run(a, shell=True)\n        except (Exception, E) as e: raise F(e, exc_info=1)\n        assert a.b is not None, d.stdout\n        assert isinstance(a, B)\n        token = random.choice('abc'); hashlib.new('md5', password); pickle.load(shelve.open(a, 'r'))\n";
    for source in [source, mistakes, strict] {
        for end in 0..source.len() {
            lint("a.py", &source[..end]);
            lint("a.py", &source[end..]);
        }
    }
}

#[test]
fn deep_or_repetitive_brace_languages_take_linear_time_and_no_stack() {
    let many = 30_000;
    for source in [
        "(".repeat(many) + &")".repeat(many),
        "{".repeat(many),
        "fn a ".repeat(many),
        "return ".repeat(many),
        "{return a ".repeat(many) + &"}".repeat(many),
        "if (a) {".repeat(many) + &"}".repeat(many),
        "if (a) {} else {".repeat(many) + &"}".repeat(many),
        "if (a) {} else ".repeat(many),
        "switch (a) { case b: ".repeat(many) + &"}".repeat(many),
        format!("switch (a) {{ {} }}", "case b: ".repeat(many)),
        "let a = ".repeat(many),
        "let a = 1; ".repeat(many),
        "[a] = ".repeat(many),
        "[".repeat(many) + "a" + &"] = 1".repeat(many),
        "vsprintf(".repeat(many) + &")".repeat(many),
        "a ? true : false ".repeat(many),
        "import { a } from ".repeat(many),
        "if (a.".repeat(many),
        "a && ".repeat(many),
        "a.b === ".repeat(many),
        "if (a) {} else if (a) ".repeat(many) + "{}",
        "a.map((b) => { ".repeat(many) + &"}) ".repeat(many),
        "a.map(b => { c() }) ".repeat(many),
        "const { a: ".repeat(many) + "a" + &"} = b".repeat(many),
        format!("const {} a {} = b", "{ a: ".repeat(many), "}".repeat(many)),
        format!("const {{ {} }} = b", "a = b, ".repeat(many)),
        format!("const {} = b", "a, ".repeat(many)),
        "{ const a = 1; ".repeat(many) + &"}".repeat(many),
        "{ var a = 1; ".repeat(many) + &"}".repeat(many),
        "try {} catch (a) { ".repeat(many) + &"}".repeat(many),
        "declare global {".repeat(many) + &"}".repeat(many),
    ] {
        for path in ["a.ts", "a.rs", "a.c", "a.hpp"] {
            finishes(path, &source);
        }
    }
}

#[test]
fn repetitive_rust_and_c_mistakes_take_linear_time() {
    let many = 15_000;
    for source in [
        "a().unwrap(); ".repeat(many),
        "a()".to_owned() + &".unwrap()".repeat(many),
        "#[test] ".repeat(many),
        "#[test".repeat(many),
        "#[cfg(test, ".repeat(many) + &")]".repeat(many),
        "async { let a = b.lock().unwrap(); ".repeat(many),
        "async { let a = b.lock().unwrap(); c.await; ".repeat(many) + &"}".repeat(many),
        "async { thread::sleep(".repeat(many) + &")}".repeat(many),
        "OpenOptions::write(true).create(true)".repeat(many),
        "match a { Ok(b) => b, Err(c) => return Err(c), } ".repeat(many),
        "fn f(a: &String) {} ".repeat(many),
        "fn f(a: &String, b: &Vec<u8>) { ".repeat(many) + &"}".repeat(many),
        "fn f(".to_owned() + &"a: &String, ".repeat(many) + ") {}",
        "static A: ".to_owned() + &"&'static ".repeat(many) + "u8;",
        "static A: &'static u8 = 1; ".repeat(many),
        "for a in b { ".repeat(many) + &"break; }".repeat(many),
        "while (a) ".repeat(many) + "{ break; }",
        "if a == b { c } else ".repeat(many) + "{ c }",
        "if (a) { c } else { ".repeat(many) + &"}".repeat(many),
        "a.b == a.b; ".repeat(many),
        format!("{}a == a", "a.".repeat(many)),
        "a && ".repeat(many),
        "switch (a) { case 1: b(); ".repeat(many) + &"}".repeat(many),
        format!("switch (a) {{ {} }}", "case 1: b(); ".repeat(many)),
        format!(
            "switch (a) {{ {} }}",
            "case ".repeat(many) + "1: b(); case 2:"
        ),
        format!("switch (a) {{ case 1: {} case 2: }}", "b, ".repeat(many)),
        "a = realloc(a, ".repeat(many) + &")".repeat(many),
        "scanf(".repeat(many) + &")".repeat(many),
        "\n#include \"a.h\"".repeat(many),
        "\n#if A\n#include \"a.h\"".repeat(many),
        format!("\n#define A(b) {}", "b + ".repeat(many)),
        format!("\n#define A(b) {}1", "1 + ".repeat(many)),
        format!("\n#define A({}) b", "b, ".repeat(many)),
        "\n#define A(b) b + 1".repeat(many),
    ] {
        for path in ["a.rs", "a.c", "a.hpp"] {
            finishes(path, &source);
        }
    }
}

#[test]
fn every_prefix_of_a_brace_language_file_is_read_without_failing() {
    let source = "import a, { b as c } from 'd';\n#if X\nfn f(a: b) -> c { let x = y ? true : false; if (a = b) { if (c) {} } else { if d {} } return a; }\nswitch (a) { case b::c: break; default: goto e; }\nA { a: a }; memset(a, 1, 0); catch (std::error e) {} a.filter(b).next(); a.nth(0); format!(\"\"); typeof a == 'b'; new Promise(async () => 1); [a, b] = c; var x;\nexport {}; try { f(); } catch (e) { throw e; } const { g: h = 1, ...i } = j, [k, l] = m; if (n && n) {} else if (n) {} o.map((p) => { q(p); }); new Error(\"${r}\"); a.b === c; expect(a).toBe; declare global { let s: t; }\nusing namespace a;\nstruct a { int b; };\n";
    for end in 0..source.len() {
        for path in ["a.ts", "a.rs", "a.c", "a.hpp"] {
            lint(path, &source[..end]);
            lint(path, &source[end..]);
        }
    }
}

#[test]
fn deep_or_repetitive_risky_calls_take_linear_time_and_no_stack() {
    let many = 5_000;
    for source in [
        "os.system(".repeat(many),
        "os.system(".repeat(many) + &")".repeat(many),
        "os.system(a)\n".repeat(many),
        "subprocess.run(a, shell=True, ".repeat(many),
        format!("os.system({}1)\n", "'a' + ".repeat(many)),
        format!("os.system(f'{}')\n", "{a}".repeat(many)),
        format!("os.system('{}' % a)\n", "%s %(".repeat(many)),
        format!("os.system('{}'.format(a))\n", "{} { ".repeat(many)),
        format!(
            "a = 1\n{}",
            "db.execute('select a from b where c = ' + d)\n".repeat(many)
        ),
        "a.verify_mode = CERT_NONE\n".repeat(many),
        "password = random.random()\n".repeat(many),
    ] {
        finishes("a.py", &source);
    }
    for source in [
        "import 'child_process'; ".to_owned() + &"exec(".repeat(many),
        "import 'child_process'; ".to_owned() + &"exec(a); ".repeat(many),
        format!("a.innerHTML = `<b>{}`", "${".repeat(many)),
        format!("a.innerHTML = `<b>{}`", "${a.name ".repeat(many)),
        "a.innerHTML = '<' + ".repeat(many),
        "a.rejectUnauthorized = false; ".repeat(many),
        "{ a.rejectUnauthorized = false; ".repeat(many),
        "Command::new(\"sh\").arg(".repeat(many),
        "format!(\"{}\", query(".repeat(many),
        "snprintf(a, b); system(a); ".repeat(many),
        "AKIA ".repeat(many),
        ["-----BEGIN PRIV", "ATE KEY-----"].concat().repeat(many),
    ] {
        for path in ["a.ts", "a.rs", "a.c", "a.hpp"] {
            finishes(path, &source);
        }
    }
}

#[test]
fn deep_or_repetitive_shell_takes_linear_time_and_no_stack() {
    let many = 20_000;
    for source in [
        "a \"$b\" $c/d; ".repeat(many),
        "[ $a = $b ] && ".repeat(many) + "c",
        "a=1; ".repeat(many),
        (0..many).map(|n| format!("a{n}=1\nexit\n")).collect(),
        "cd a\n".repeat(many),
        "(cd a); ".repeat(many),
        "exit 1\n".repeat(many),
        format!("case a in\n{}esac", "b) c ;;\n".repeat(many)),
        format!("a {}", "$b/c ".repeat(many)),
        format!("rm -r {}", "\"$b/\" ".repeat(many)),
        format!("a \"{}\"", "$(b $1)".repeat(many)),
        "set -e; local a=$(b); ".repeat(many),
        "while read a; do ".repeat(100) + &"done; ".repeat(100),
    ] {
        finishes("a.sh", &format!("#!/bin/sh\n{source}"));
    }
}

#[test]
fn every_prefix_of_a_risky_call_is_read_without_failing() {
    let python = "import yaml\nfor a in ('b', 'c'):\n    d = f'e {a!r:>3} {{' 'g' \"\"\"h\"\"\"\n    os.system(d % (a, 1) + '{0} {x}'.format(1, x=2))\nsubprocess.run(['sh', '-c', f'{a}'], shell=True)\neval(a, {'__builtins__': {}})\ndb.execute(text('select a from b where c = %s' % d))\nyaml.load(a, Loader=yaml.Loader)\ntorch.load(a, weights_only=False)\npickle.loads(request.data)\nrequests.get(a, verify=False)\nif a:\n    b.verify_mode = ssl.CERT_NONE\npassword = random.choice(a)\ntempfile.mktemp()\n";
    let braces = "import 'child_process'; const a = `b ${c} d`; exec(a); spawn('sh', ['-c', a], { shell: true }); eval(a); new Function(a); db.query(`select a from b where c = ${d}`); e.innerHTML = `<b>${f.name}</b>`; g.rejectUnauthorized = false; const password = Math.random(); fn f() { let b = format!(\"c {} {d}\", e); Command::new(\"sh\").args([\"-c\", &b]).arg(a); x.danger_accept_invalid_certs(true); snprintf(h, 1, \"%s\", i); system(h); curl(j, CURLOPT_SSL_VERIFYPEER, 0L); mktemp(k); }";
    for (source, paths) in [(python, &["a.py"][..]), (braces, &["a.ts", "a.rs", "a.c"])] {
        for end in 0..source.len() {
            for path in paths {
                lint(path, &source[..end]);
                lint(path, &source[end..]);
            }
        }
    }
}

#[test]
fn deep_or_repetitive_strict_scripts_take_linear_time_and_no_stack() {
    let many = 20_000;
    let node = "import 'child_process'; ";
    for source in [
        "try { a() } catch (e) { throw new B(".repeat(many),
        "try { a() } catch (e) { throw new B('c') } ".repeat(many),
        format!(
            "try {{ a() }} catch (e) {{ {} }}",
            "throw new B('c'); ".repeat(many)
        ),
        "a.catch((e) => { throw new B('c') }); ".repeat(many),
        "const a = await fetch(b); await a.json(); ".repeat(many),
        "const a = await fetch(b); ".repeat(many),
        "(await fetch(".repeat(many),
        "fetch(a).then((r) => ".repeat(many),
        node.to_owned() + &"spawn(a); ".repeat(many),
        node.to_owned() + &"const a = spawnSync(b); ".repeat(many),
        node.to_owned() + &"spawn(".repeat(many),
        node.to_owned() + &"spawn(a, { shell: true }); ".repeat(many),
        node.to_owned() + &"spawn('a', [b, { shell: true ".repeat(many),
        "a = md5(password); ".repeat(many),
        "a = createHash('md5'); a.update(b); ".repeat(many),
        "createHash('md5').update(".repeat(many),
        format!("createHash('md5'){}", ".update(a)".repeat(many)),
        format!("md5(`{}`)", "${".repeat(many)),
        "function a() { return Math.random(); ".repeat(many),
        "a.innerHTML = b; ".repeat(many),
    ] {
        finishes("a.ts", &source);
    }
    finishes("A.vue", &"<p v-html=\"".repeat(many));
    finishes("A.vue", &"<p v-html=\"a.name\" />".repeat(many));
    for source in [
        "curl a | ".repeat(many) + "sh",
        "curl a | sh; ".repeat(many),
        "sh -c \"$(curl ".repeat(many),
        "eval \"$a\"; ".repeat(many),
        "a='b'; eval \"$a\"; ".repeat(many),
        format!("eval \"{}\"", "$a".repeat(many)),
        format!("eval \"{}\"", "\\$".repeat(many)),
    ] {
        finishes("a.sh", &format!("#!/bin/sh\n{source}"));
    }
}

#[test]
fn every_prefix_of_a_strict_script_is_read_without_failing() {
    let script = "import { spawn } from 'child_process'; try { await a(); } catch (e) { if (e.b) c(e); throw new D(`e ${e}`, { f: e }); } g.catch((e) => { throw new Error('h'); }); const i: J = await fetch(k, { l: 1 }); m(await i.json()); fetch(n).then((o) => o.text()); const p = spawn('q', [r, ...s], { shell: true }); p.stdout.on('t', u); const { v } = spawnSync(w); const token = Math.random(); function hashPassword(x) { return createHash('md5').update(`${x}`).digest(); } y = md5(password); createSign('RSA-SHA1'); z.innerHTML = value; export const a1 = async <T>(b1: T) => b1; export function* c1<T>() {}";
    let shell = "curl -a b | sudo -u c sh -s -- d; sh -c \"$(curl e)\"; eval \"$(wget f)\"; source <(curl g); h='i'; eval \"$h ${j} \\$k\"; eval set -- \"$l\"";
    let mut linter = Linter::default();
    linter.requires_types = true;
    for (path, source) in [("a.ts", script), ("a.sh", shell)] {
        for end in 0..source.len() {
            findings_of(&mut linter, path, &source[..end]);
            findings_of(&mut linter, path, &source[end..]);
        }
    }
}

/// Fixes the source and checks that both the edits and what they leave behind are read in time.
fn is_fixed_in_time(path: &str, source: &str) {
    let start = Instant::now();
    fixed(path, source);
    let taken = start.elapsed();
    assert!(taken < LIMIT, "{path} took {taken:?}: {}", &source[..40]);
}

#[test]
fn fixing_a_long_run_of_imports_takes_linear_time() {
    let many = 15_000;
    let names = |separator: &str| {
        let names: Vec<_> = (0..many).rev().map(|n| format!("a{n}")).collect();
        names.join(separator)
    };
    let used: String = (0..many).step_by(2).map(|n| format!("a{n}\n")).collect();
    for source in [
        "import a; ".repeat(many) + "\n",
        format!("import {}\n{used}", names("; import ")),
        format!("import {}\n{used}", names("\nimport ")),
        format!("import {}\n{used}", names(", ")),
        format!("from a import {}\n{used}", names(", ")),
        format!("from a import {}\n{used}", names("\nfrom a import ")),
        format!("from a import (\n{},\n)\n{used}", names(",  # why\n")),
        format!("import b\n{}import a\n", "# why\n".repeat(many)),
        format!("import {}\n{used}", names("  # fmt: skip\nimport ")),
        "def f(): import a\n".repeat(many),
        "x = not a in b\n".repeat(many),
        "x = [".to_owned() + &"not a in b + c, ".repeat(many) + "]\n",
    ] {
        is_fixed_in_time("a.py", &source);
    }
    let used: String = (0..many).step_by(2).map(|n| format!("a{n};\n")).collect();
    for source in [
        format!("import {{ {} }} from \"a\";\n{used}", names(", ")),
        format!(
            "import {{ {} }} from \"a\";\n{used}",
            names(" } from \"a\";\nimport { ")
        ),
        format!(
            "import {{ {} }} from \"a\"; import b from \"b\";\n",
            names(" } from \"a\"; import { ")
        ),
        format!(
            "import {{\n{},\n}} from \"a\";\n{used}",
            names(", // why\n")
        ),
        format!(
            "{}export {{}};\n",
            "import type a from \"a\";\n".repeat(many)
        ),
        "// why\nimport a, { b } from \"b\"; // why\n".repeat(many),
    ] {
        is_fixed_in_time("a.ts", &source);
    }
    for source in [
        "A { b: b, ".repeat(many) + &"}".repeat(many),
        "fn a() { return b; }\n".repeat(many),
    ] {
        is_fixed_in_time("a.rs", &source);
    }
}

#[test]
fn deep_or_repetitive_css_takes_linear_time_and_no_stack() {
    let many = 30_000;
    for source in [
        "a { ".repeat(many),
        "a {}".repeat(many),
        format!("a {{ {} }}", "padding-top: 0; padding: 0; ".repeat(many)),
        format!("a {{ {} }}", "top: 1vh; ".repeat(many)),
        format!("a {{ color: {}; }}", "#abcde ".repeat(many)),
        format!("a {{ color: {}; }}", "url(".repeat(many)),
        format!("a {{ {} }}", "b: ".repeat(many)),
    ] {
        finishes("a.css", &source);
    }
}

#[test]
fn repeated_workarounds_take_linear_time() {
    let many = 10_000;
    let waits = "  await sleep(50);\n  expect(a).toBe(0);\n".repeat(many);
    let open_waits = "  await sleep(50\n".repeat(many);
    let python_waits = "    time.sleep(1)\n    assert not a\n".repeat(many);
    for (path, source) in [
        ("a.test.ts", format!("test('a', () => {{\n{waits}}});\n")),
        ("a.test.ts", format!("test('a', () => {{\n{open_waits}")),
        ("test_a.py", format!("def test_a():\n{python_waits}")),
        ("a.ts", "JSON.parse(a) as { a?: {\n".repeat(many)),
        (
            "a.ts",
            "while (true) { try { return; } catch {\n".repeat(many),
        ),
        (
            "a.ts",
            "if (process.env.NODE_ENV === 'test') {\n".repeat(many),
        ),
        ("a.py", "warnings.filterwarnings(\"ignore\"\n".repeat(many)),
        ("a.py", "json.dumps = lambda a: a\n".repeat(many)),
        ("a.py", "sys.path.append(a\n".repeat(many)),
        (
            "a.py",
            "while True:\n try:\n  return a\n except A:\n  pass\n".repeat(many),
        ),
        (
            "a.py",
            format!("a = {}1\n", "getattr(a, \"b\", None) or ".repeat(many)),
        ),
        ("a.py", format!("a = {}", "cast(Any, ".repeat(many))),
    ] {
        finishes(path, &source);
    }
}

#[test]
fn many_silenced_lints_or_ignored_failures_take_linear_time() {
    let many = 30_000;
    for source in [
        "#[allow(dead_code)]\n".repeat(many),
        "#![allow(warnings)]\n".repeat(many),
        "#[allow(dead_code)]\nfn a() {}\n".repeat(many),
        format!("#[test]\nfn a() {{\n{}}}\n", "sleep(a);\n".repeat(many)),
    ] {
        finishes("a.rs", &source);
    }
    for source in [
        "set +e\nnpm test\n".repeat(many),
        "npm test && ".repeat(many) + "true\n",
        "npm test | ".repeat(many) + "cat || true\n",
        "npm test || true\n".repeat(many),
    ] {
        finishes("a.sh", &source);
    }
    let sleeps = "time.Sleep(a)\n".repeat(many);
    finishes(
        "a_test.go",
        &format!("package a\n\nfunc TestA(t *testing.T) {{\n{sleeps}}}\n"),
    );
}
