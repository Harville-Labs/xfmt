use xfmt_lint::Linter;

use crate::support::{assert_fires, assert_only, assert_silent, findings_of};

const CAUSE: &str = "lost-cause";
const RESPONSE: &str = "unchecked-response";
const PROCESS: &str = "unchecked-process";
const HASH: &str = "weak-hash";
const RANDOM: &str = "weak-random";
const HTML: &str = "raw-html";
const SHELL: &str = "shell-injection";

fn after_import(calls: &[&str]) -> Vec<String> {
    let import = "import { spawn, spawnSync } from 'node:child_process';\n";
    calls.iter().map(|call| format!("{import}{call}")).collect()
}

fn check_processes(rule: &str, broken: &[&str], fine: &[&str]) {
    let (broken, fine) = (after_import(broken), after_import(fine));
    let broken: Vec<_> = broken.iter().map(String::as_str).collect();
    let fine: Vec<_> = fine.iter().map(String::as_str).collect();
    assert_fires("a.ts", rule, &broken);
    assert_silent("a.ts", rule, &fine);
}

#[test]
fn an_error_in_place_of_a_caught_one_keeps_it() {
    assert_only(
        "a.ts",
        CAUSE,
        4,
        "try {\n  a();\n} catch (error) {\n  throw new Error(\"bad\");\n}\n",
        "try {\n  a();\n} catch (error) {\n  throw new Error(\"bad\", { cause: error });\n}\n",
    );
    assert_fires(
        "a.ts",
        CAUSE,
        &[
            "try {\n  await a();\n} catch {\n  throw new ApiError(DOWN);\n}\n",
            "try {\n  a();\n} catch (e) {\n  throw new Error(`bad: ${e.message}`);\n}\n",
            "try {\n  a();\n} catch (e) {\n  throw new Error(describe(e, \"bad\"));\n}\n",
            "try {\n  a();\n} catch (e) {\n  if (tries > 3) {\n    throw new Error(\"bad\");\n  }\n}\n",
            "await a().catch((e) => {\n  throw new Error(\"bad\");\n});\n",
            "await a().catch(() => {\n  throw new Error(\"bad\");\n});\n",
        ],
    );
}

#[test]
fn an_error_that_the_code_knows_or_reports_needs_no_cause() {
    assert_silent(
        "a.ts",
        CAUSE,
        &[
            "try {\n  a();\n} catch (cause) {\n  throw new ApiError(\"bad\", null, { cause });\n}\n",
            "try {\n  a();\n} catch (e) {\n  throw new ApiError({ text: \"bad\", cause: wrap(e) });\n}\n",
            "try {\n  a();\n} catch (e) {\n  throw new SignInError(e);\n}\n",
            "try {\n  a();\n} catch (e) {\n  if (e instanceof Gone) throw new NotFound(e.message);\n  throw e;\n}\n",
            "try {\n  a();\n} catch (e) {\n  const status = statusOf(e);\n  if (status === 404) {\n    throw new NotFound(\"bad\");\n  }\n  throw e;\n}\n",
            "try {\n  a();\n} catch (e) {\n  console.error(e);\n  throw new Error(\"bad\");\n}\n",
            "await a().catch((e) => {\n  throw new Error(reportError(e, \"bad\"));\n});\n",
            "try {\n  return JSON.parse(text);\n} catch {\n  throw new Error(\"not JSON\");\n}\n",
            "try {\n  url = new URL(text);\n} catch {\n  throw new Error(\"not a URL\");\n}\n",
            "try {\n  a();\n} catch (e) {\n  b(() => {\n    throw new Error(\"later\");\n  });\n}\n",
            "try {\n  throw new Error(\"bad\");\n} finally {\n  b();\n}\n",
            "if (a) {\n  throw new Error(\"bad\");\n}\n",
        ],
    );
    let test = "try {\n  a();\n} catch (e) {\n  throw new Error(\"bad\");\n}\n";
    assert_silent("a.test.ts", CAUSE, &[test]);
}

#[test]
fn a_response_is_read_after_a_look_at_its_status() {
    assert_only(
        "a.ts",
        RESPONSE,
        1,
        "const a = await fetch(url);\nb(await a.json());\n",
        "const a = await fetch(url);\nif (!a.ok) throw new Error(\"bad\");\nb(await a.json());\n",
    );
    assert_fires(
        "a.ts",
        RESPONSE,
        &[
            "const a = await (await fetch(url)).blob();\n",
            "const a = fetch(url).then((r) => r.json());\n",
            "const a = fetch(url).then(r => r.text()).then(b);\n",
            "async function f() {\n  const a: Response = await this.fetch(url, { method: \"POST\" });\n  return b.parse(\n    await a.json(),\n  );\n}\n",
        ],
    );
    assert_silent(
        "a.ts",
        RESPONSE,
        &[
            "const a = await fetch(url);\nif (a.status === 204) b();\nc(await a.json());\n",
            "const a = await fetch(url);\ncheck(a);\nb(await a.json());\n",
            "const a = fetch(url).then((r) => (r.ok ? r.json() : null));\n",
            "const a = fetch(url).then(check).then((r) => r.json());\n",
            "const a = await fetch(url);\nreturn a;\n",
            "const a = await fetch(\"?/save\");\nconst b = deserialize<A, B>(\n  await a.text(),\n);\n",
            "const a = await fetch(url);\nawait a.arrayBuffer();\n",
            "const a = await (await fetch(\"data:text/plain,a\")).text();\n",
            "const a = await (await fetch(canvasDataUrl)).blob();\n",
            "const a = await (await fetch(new URL(\"a.wasm\", import.meta.url))).arrayBuffer();\n",
            "const [job] = await queue.fetch(name);\njob.text();\n",
        ],
    );
    assert_silent(
        "a.test.ts",
        RESPONSE,
        &["await (await fetch(url)).json();\n"],
    );
}

#[test]
fn a_program_that_fails_is_noticed() {
    check_processes(
        PROCESS,
        &[
            "spawnSync(\"git\", [\"fetch\"]);\n",
            "spawn(\"git\", [\"fetch\"]);\n",
            "const a = spawnSync(\"git\", [\"log\"]).stdout.toString();\n",
            "const { stdout } = spawnSync(\"git\", [\"log\"]);\n",
            "const a = spawnSync(\"git\", [\"log\"]);\nb(a.stdout);\n",
            "const a = spawn(\"git\", [\"log\"]);\na.stdout.on(\"data\", b);\n",
        ],
        &[
            "const a = spawnSync(\"git\", [\"log\"]);\nif (a.status !== 0) b();\n",
            "const { status, stdout } = spawnSync(\"git\", [\"log\"]);\n",
            "const a = spawnSync(\"git\", [\"log\"]).status;\n",
            "const a = (spawnSync(\"git\", [\"log\"]).stdout || \"\").trim();\n",
            "const a = spawnSync(\"git\", [\"log\"]);\ncheck(a);\n",
            "function f() {\n  return spawnSync(\"git\", [\"log\"]);\n}\n",
            "const a = spawn(\"git\", [\"log\"]);\na.on(\"close\", b);\n",
            "const a = spawn(\"git\", [\"log\"]);\nawait once(a, \"exit\");\n",
            "const a = spawn(\"vite\");\nb(() => a.kill());\n",
            "spawn(\"code\", [\".\"], { detached: true }).unref();\n",
            "spawn(\"git\", [\"log\"]).on(\"close\", b);\n",
            "spawnSync(\"taskkill\", [\"/pid\", pid]);\n",
            "spawnSync(`taskkill /pid ${pid}`, options);\n",
            "child.spawn(\"a\");\n",
        ],
    );
    assert_fires("a.ts", PROCESS, &["Bun.spawnSync([\"git\", \"fetch\"]);\n"]);
    assert_silent(
        "a.ts",
        PROCESS,
        &[
            "spawnSync(\"git\");\n",
            "const a = Bun.spawn([\"git\"]);\nawait a.exited;\n",
        ],
    );
}

#[test]
fn a_shell_option_takes_no_value() {
    check_processes(
        SHELL,
        &[
            "const a = spawn(\"git\", [\"clone\", url], { shell: true });\n",
            "const a = spawn(\"npm\", args, { shell: true });\n",
            "const a = spawn(tool, { shell: true });\n",
            "const a = spawn(\"npm\", [\"run\", ...rest], { stdio: \"inherit\", shell: true });\n",
        ],
        &[
            "const a = spawn(\"git\", [\"clone\", url]);\n",
            "const a = spawn(\"npm\", [\"run\", \"build\"], { shell: true });\n",
            "const args = [\"run\", \"build\"];\nconst a = spawn(\"npm\", args, { shell: true });\n",
            "const a = spawn(command, { shell: true });\n",
            "const a = spawn(\"npm\", args.map(quote), { shell: true });\n",
            "const a = spawn(\"npm\", args, { shell: isWindows });\n",
        ],
    );
}

#[test]
fn a_secret_has_no_broken_hash() {
    assert_only(
        "a.ts",
        HASH,
        1,
        "const a = createHash(\"md5\").update(password).digest(\"hex\");\n",
        "const a = createHash(\"md5\").update(content).digest(\"hex\");\n",
    );
    assert_fires(
        "a.ts",
        HASH,
        &[
            "const a = crypto.createHash('sha1').update(`${user.token}:a`).digest();\n",
            "const a = createHash(\"SHA1\");\na.update(salt);\na.update(password);\n",
            "const passwordHash = createHash(\"md5\").update(input).digest(\"hex\");\n",
            "function hashPassword(text: string) {\n  return createHash(\"md5\").update(text).digest(\"hex\");\n}\n",
            "const a = md5(password);\n",
            "const a = CryptoJS.MD5(password + salt);\n",
            "const a = createSign(\"RSA-SHA1\").update(b).sign(key);\n",
        ],
    );
    assert_silent(
        "a.ts",
        HASH,
        &[
            "const a = createHash(\"sha256\").update(token).digest(\"hex\");\n",
            "const a = createHash(\"md5\").update(salt + email).digest(\"hex\");\n",
            "const a = createHash(\"sha1\").update(tokenize(text)).digest(\"hex\");\n",
            "const etag = md5(body);\n",
            "const a = createHash(\"sha1\").update(password).digest(\"hex\");\nfetch(`https://api.pwnedpasswords.com/range/${a}`);\n",
            "const a = createSign(\"RSA-SHA256\").update(b).sign(key);\n",
            "const a = createHmac(\"sha1\", secret).update(url).digest();\n",
        ],
    );
}

#[test]
fn a_token_is_not_made_with_math_random() {
    assert_fires(
        "a.ts",
        RANDOM,
        &[
            "const token = Math.random().toString(36);\n",
            "const a = { sessionId: Math.random().toString(36) };\n",
            "function generateToken() {\n  return Math.random().toString(36).slice(2);\n}\n",
            "const createPassword = (length: number) => {\n  let text = \"\";\n  for (let i = 0; i < length; i++) {\n    text += letters[Math.floor(Math.random() * letters.length)];\n  }\n  return text;\n};\n",
        ],
    );
    assert_silent(
        "a.ts",
        RANDOM,
        &[
            "const id = `tab-${Math.random().toString(36)}`;\n",
            "function sampleToken(tokens: string[]) {\n  return tokens[Math.floor(Math.random() * tokens.length)];\n}\n",
            "const delay = Math.random() * 100;\nconst token = read();\n",
        ],
    );
}

#[test]
fn a_value_becomes_no_html() {
    assert_fires(
        "a.ts",
        HTML,
        &["function f(a: HTMLElement, value: string) {\n  a.innerHTML = value;\n}\n"],
    );
    assert_silent(
        "a.ts",
        HTML,
        &[
            "function f(a: HTMLElement, html: string) {\n  a.innerHTML = html;\n}\n",
            "function f(a: HTMLElement, value: string) {\n  a.textContent = value;\n}\n",
            "a.innerHTML = PLACEHOLDER;\n",
            "a.innerHTML = null;\n",
            "function f(value: string) {\n  template.innerHTML = value;\n}\n",
            "const value = DOMPurify.sanitize(text);\na.innerHTML = value;\n",
        ],
    );
    assert_only(
        "A.vue",
        HTML,
        2,
        "<template>\n  <p v-html=\"item.title\"></p>\n</template>\n",
        "<template>\n  <p v-html=\"item.html\"></p>\n  <p v-html=\"clean(item.title)\"></p>\n</template>\n",
    );
}

#[test]
fn an_exported_function_says_what_it_returns_if_asked() {
    let mut linter = Linter::default();
    linter.requires_types = true;
    let mut count = |path: &str, source: &str| {
        let found = findings_of(&mut linter, path, source);
        let missing = found
            .iter()
            .filter(|finding| finding.rule.name() == "missing-types");
        missing.count()
    };
    for source in [
        "export function f(a: string) {\n  return a;\n}\n",
        "export default async function () {\n  return 1;\n}\n",
        "export function f<T extends A<B>>(a: T) {\n  return a;\n}\n",
        "export const f = (a: string) => a;\n",
        "export const f = async <T>(a: T) => {\n  return a;\n};\n",
        "export const f = a => a;\n",
    ] {
        assert_eq!(count("a.ts", source), 1, "should fire:\n{source}");
    }
    for source in [
        "export function f(a: string): string {\n  return a;\n}\n",
        "export function f(a: unknown): asserts a is B {\n  b(a);\n}\n",
        "export const f = (a: string): string => a;\n",
        "export const f: F = (a) => a;\n",
        "export const a = 1;\n",
        "export const a = b((c) => c);\n",
        "function f(a: string) {\n  return a;\n}\n",
        "export { f };\n",
    ] {
        assert_eq!(count("a.ts", source), 0, "should stay silent:\n{source}");
    }
    let source = "export function View() {\n  return a;\n}\n";
    for path in ["a.js", "a.test.ts", "a.tsx", "a.d.ts", "+server.ts"] {
        assert_eq!(count(path, source), 0, "{path}");
    }
    assert_silent("a.ts", "missing-types", &[source]);
}
