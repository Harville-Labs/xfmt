use crate::support::{assert_fires, assert_only, assert_silent};

const SHELL: &str = "shell-injection";
const CODE: &str = "dynamic-code";
const SQL: &str = "sql-injection";
const LOAD: &str = "unsafe-load";
const TLS: &str = "unverified-tls";
const HTML: &str = "raw-html";

#[test]
fn a_python_shell_command_holds_no_value() {
    assert_only(
        "a.py",
        SHELL,
        2,
        "import os\nos.system(f\"git clone {url}\")\n",
        "import os\nos.system(\"git clone a\")\n",
    );
    assert_fires(
        "a.py",
        SHELL,
        &[
            "subprocess.run(\"ls \" + path, shell=True)\n",
            "subprocess.run(\"ls %s\" % path, shell=1)\n",
            "subprocess.run(a, shell=True, check=True)\n",
            "subprocess.run(self.command, shell=True)\n",
            "subprocess.run([\"ls\", path], shell=True)\n",
            "os.system(f\"{command} 2>&1\")\n",
            "def f(command):\n    os.system(command)\n",
            "subprocess.run(\"ls {}\".format(path), shell=True, check=True)\n",
            "subprocess.run(\" \".join(command), shell=True)\n",
            "subprocess.run([\"bash\", \"-c\", f\"ls {path}\"])\n",
            "def f(path):\n    command = f\"ls {path}\"\n    subprocess.run(command, shell=True)\n",
            "command = \"ls \"\ncommand += \"-l \" + path\nos.popen(command)\n",
        ],
    );
    assert_silent(
        "a.py",
        SHELL,
        &[
            "subprocess.run([\"ls\", f\"{path}\"])\n",
            "cmd = \"ls \" + path\ndef getoutput(cmd):\n    pass\n",
            "os.system(\"ls '%s'\" % path.replace(\"'\", \"\"))\n",
            "subprocess.run(f\"ls {path}\")\n",
            "subprocess.run(f\"ls {shlex.quote(path)}\", shell=True)\n",
            "subprocess.run(f\"ls {FOLDER}\", shell=True)\n",
            "subprocess.run(f\"kill {os.getpid()}\", shell=True)\n",
            "subprocess.run(f\"ls {'-l' if long else ''}\", shell=True)\n",
            "subprocess.run(\"ls -l\", shell=True)\n",
            "command = \"ls\"\nsubprocess.run(command, shell=True)\n",
            "subprocess.run(\"a\" if b else \"c\", shell=True)\n",
            "subprocess.run(shlex.join(command), shell=True)\n",
            "subprocess.run([\"npm\", \"ci\"], shell=True)\n",
            "tool = \"ls\"\nsubprocess.run(f\"which {tool}\", shell=True)\n",
            "tool = \"/sbin/ls\"\nif mac:\n    tool = \"/usr\" + tool\nos.system(tool)\n",
            "for tool in (\"ls\", \"cat\"):\n    os.system(f\"which {tool}\")\n",
        ],
    );
    assert_silent("tests/test_a.py", SHELL, &["os.system(f\"ls {path}\")\n"]);
}

#[test]
fn a_node_shell_command_holds_no_value() {
    let import = "import { exec, execSync, spawn } from 'node:child_process';\n";
    let broken = format!("{import}execSync(`git clone ${{url}}`);\nspawn(exec);\n");
    let fine = format!("{import}execSync('git status');\nspawn(exec);\n");
    assert_only("a.ts", SHELL, 2, &broken, &fine);
    for (call, fires) in [
        ("exec('ls ' + path)", true),
        ("spawn(`ls ${path}`, { shell: true })", true),
        ("spawn('sh', ['-c', `ls ${path}`])", true),
        ("const command = `ls ${path}`;\nexec(command)", true),
        ("spawn('ls', [`${path}`])", false),
        ("exec(`ls ${FOLDER}`)", false),
        ("exec(find() + ' list')", false),
        ("const tool = a ? b + ' add' : c;\nexec(tool + ' x')", false),
        ("exec(`kill ${process.pid}`)", false),
        ("pattern.exec(`ls ${path}`)", false),
        ("const tool = 'ls';\nexec(`which ${tool}`)", false),
    ] {
        let source = format!("{import}{call};\n");
        let check = if fires { assert_fires } else { assert_silent };
        check("a.ts", SHELL, &[&source]);
    }
    assert_silent("a.ts", SHELL, &["exec(`ls ${path}`);\n"]);
}

#[test]
fn a_native_shell_command_holds_no_value() {
    assert_fires(
        "a.rs",
        SHELL,
        &[
            "fn f() { Command::new(\"sh\").arg(\"-c\").arg(format!(\"ls {path}\")); }\n",
            "fn f() { Command::new(\"bash\").args([\"-c\", &format!(\"ls {}\", path)]); }\n",
            "fn f() { let line = format!(\"ls {path}\");\n Command::new(\"sh\").arg(\"-c\").arg(&line); }\n",
        ],
    );
    assert_silent(
        "a.rs",
        SHELL,
        &[
            "fn f() { Command::new(\"sh\").arg(\"-c\").arg(\"ls\"); }\n",
            "fn f() { Command::new(\"ls\").arg(format!(\"{path}\")); }\n",
            "fn f() { Command::new(\"sh\").arg(\"-c\").arg(format!(\"ls {FOLDER}\")); }\n",
        ],
    );
    assert_fires(
        "a.c",
        SHELL,
        &["void f(char *p) { char b[99]; snprintf(b, sizeof b, \"ls %s\", p); system(b); }\n"],
    );
    assert_silent(
        "a.c",
        SHELL,
        &[
            "void f(int p) { char b[99]; snprintf(b, sizeof b, \"kill %d\", p); system(b); }\n",
            "void f(char *p) { system(\"ls\"); system(p); }\n",
        ],
    );
}

#[test]
fn text_does_not_run_as_code() {
    assert_only("a.py", CODE, 1, "a = eval(text)\n", "a = eval(\"1 + 1\")\n");
    assert_only("a.js", CODE, 1, "eval(text);\n", "model.eval(text);\n");
    assert_fires(
        "a.py",
        CODE,
        &[
            "exec(f\"import {name}\")\n",
            "eval(x, {\"__builtins__\": {}})\n",
        ],
    );
    assert_silent(
        "a.py",
        CODE,
        &[
            "model.eval()\n",
            "exec(source, namespace)\n",
            "exec(compile(tree, name, \"exec\"))\n",
            "eval(code, {\"__builtins__\": {}})\n",
        ],
    );
    assert_fires("a.ts", CODE, &["const f = new Function('a', body);\n"]);
    assert_silent(
        "a.ts",
        CODE,
        &[
            "const f = new Function('return this');\n",
            "class A { eval(a: B) {} }\n",
        ],
    );
}

#[test]
fn a_query_takes_its_values_separately() {
    assert_only(
        "a.py",
        SQL,
        1,
        "db.execute(f\"SELECT a FROM b WHERE id = {user}\")\n",
        "db.execute(\"SELECT a FROM b WHERE id = %s\", (user,))\n",
    );
    assert_fires(
        "a.py",
        SQL,
        &[
            "db.execute(\"SELECT a FROM b WHERE name = '%s'\" % name)\n",
            "db.execute(\"DELETE FROM b WHERE id = {}\".format(row))\n",
            "db.execute(f\"SELECT {columns} FROM b WHERE id = {row}\")\n",
            "db.execute(\"SELECT a FROM b WHERE id = \" + row)\n",
            "db.execute(text(f\"SELECT a FROM b WHERE name LIKE '%{name}%'\"))\n",
            "db.execute(f\"INSERT INTO b VALUES ('{name}', 1)\")\n",
            "db.execute(\"SELECT a FROM b \" f'WHERE id = {row}')\n",
            "query = f\"\"\"\n    SELECT a FROM b\n    WHERE id = {row}\n\"\"\"\ndb.execute(query)\n",
        ],
    );
    assert_silent(
        "a.py",
        SQL,
        &[
            "db.execute(f\"SELECT a FROM {table} WHERE id = %s\", (row,))\n",
            "db.execute(f\"SELECT a FROM b WHERE id IN ({marks})\", rows)\n",
            "db.execute(f\"SELECT a FROM b WHERE id = {placeholder}\", rows)\n",
            "db.execute(f\"SELECT a FROM b WHERE id = {LIMIT}\")\n",
            "db.execute(f\"SELECT a FROM b WHERE id = {int(row)}\")\n",
            "db.execute(f\"SELECT a FROM b JOIN c ON b.id = {other}.id\")\n",
            "db.execute(f'SELECT a FROM {table}')\n",
            "log.query(f\"select one, not {name}\")\n",
        ],
    );
    assert_fires(
        "a.ts",
        SQL,
        &[
            "await db.query(`SELECT * FROM users WHERE email = '${email}'`);\n",
            "await db.$queryRawUnsafe(`SELECT * FROM users WHERE id = ${id}`);\n",
            "db.exec(\"DELETE FROM users WHERE id = \" + id);\n",
        ],
    );
    assert_silent(
        "a.ts",
        SQL,
        &[
            "await sql`SELECT * FROM users WHERE id = ${id}`;\n",
            "await db.execute(sql`SELECT * FROM users WHERE id = ${id}`);\n",
            "await db.query(`SELECT * FROM users WHERE id = $${index}`, values);\n",
            "await db.query(`UPDATE users SET ${columns.join(', ')} WHERE id = ?`, values);\n",
        ],
    );
    assert_fires(
        "a.rs",
        SQL,
        &["fn f() { sqlx::query(&format!(\"SELECT a FROM b WHERE id = {row}\")); }\n"],
    );
}

#[test]
fn a_loader_runs_no_code_from_a_file() {
    let yaml = "import yaml\n\na = yaml.load(b)\n";
    assert_only(
        "a.py",
        LOAD,
        3,
        yaml,
        "import yaml\n\na = yaml.safe_load(b)\n",
    );
    assert_fires(
        "a.py",
        LOAD,
        &[
            "import yaml\na = yaml.load(b, Loader=yaml.Loader)\n",
            "a = torch.load(b, map_location=c, weights_only=False)\n",
            "a = np.load(b, allow_pickle=True)\n",
            "a = pickle.loads(request.data)\n",
            "body = requests.get(url).content\na = pickle.loads(body)\n",
            "a = pickle.load(file)\n",
            "a = dill.loads(b)\n",
            "a = marshal.loads(b)\n",
            "pickle.dump(a, b)\na = marshal.loads(b)\n",
            "a = shelve.open(b, \"r\")\n",
            "a = shelve.open(b, flag=\"r\")\n",
        ],
    );
    assert_silent(
        "a.py",
        LOAD,
        &[
            "import yaml\na = yaml.load(b, Loader=yaml.SafeLoader)\n",
            "import yaml\na = yaml.load(b, Loader=PlainLoader)\n",
            "yaml = YAML()\na = yaml.load(b)\n",
            "a = torch.load(b)\n",
            "a = pickle.loads(pickle.dumps(b))\n",
            "pickle.dump(a, file)\na = pickle.load(file)\n",
            "a = shelve.open(b)\n",
            "a = json.load(b)\n",
            "np.savez(b, c, allow_pickle=True)\n",
        ],
    );
}

#[test]
fn a_connection_checks_its_certificate() {
    assert_only(
        "a.py",
        TLS,
        1,
        "a = requests.get(url, verify=False)\n",
        "a = requests.get(url, verify=\"ca.pem\")\n",
    );
    assert_fires(
        "a.py",
        TLS,
        &[
            "a = httpx.AsyncClient(verify=False)\n",
            "session.verify = False\n",
            "context = ssl._create_unverified_context()\n",
            "ssl._create_default_https_context = ssl._create_unverified_context\n",
            "context.verify_mode = ssl.CERT_NONE\n",
        ],
    );
    assert_silent(
        "a.py",
        TLS,
        &[
            "a = jwt.decode(token, verify=False)\n",
            "self.verify_mode = ssl.CERT_NONE\n",
            "if insecure:\n    context.verify_mode = ssl.CERT_NONE\n",
            "if (\n    insecure\n):\n    context.verify_mode = ssl.CERT_NONE\n",
        ],
    );
    assert_fires(
        "a.ts",
        TLS,
        &[
            "const agent = new Agent({ rejectUnauthorized: false });\n",
            "process.env.NODE_TLS_REJECT_UNAUTHORIZED = '0';\n",
            "options.rejectUnauthorized = false;\n",
        ],
    );
    assert_silent(
        "a.ts",
        TLS,
        &[
            "const agent = new Agent({ rejectUnauthorized: isStrict });\n",
            "if (mode === 'prefer') options.rejectUnauthorized = false;\n",
            "if (mode === 'prefer') {\n  options.rejectUnauthorized = false;\n}\n",
            "switch (mode) {\n  case 'prefer': {\n    options.rejectUnauthorized = false;\n  }\n}\n",
        ],
    );
    assert_fires(
        "a.rs",
        TLS,
        &["fn f() { Client::builder().danger_accept_invalid_certs(true).build(); }\n"],
    );
    assert_silent(
        "a.rs",
        TLS,
        &["fn f() { builder.danger_accept_invalid_certs(options.insecure); }\n"],
    );
    assert_fires(
        "a.c",
        TLS,
        &["void f(CURL *c) { curl_easy_setopt(c, CURLOPT_SSL_VERIFYPEER, 0L); }\n"],
    );
    assert_silent(
        "tests/test_a.py",
        TLS,
        &["requests.get(url, verify=False)\n"],
    );
}

#[test]
fn page_text_is_not_written_as_html() {
    assert_only(
        "a.ts",
        HTML,
        1,
        "list.innerHTML = `<li>${user.name}</li>`;\n",
        "list.innerHTML = `<li>${escapeHtml(user.name)}</li>`;\n",
    );
    assert_fires(
        "a.ts",
        HTML,
        &[
            "list.innerHTML = users.map((user) => `<li>${user.name}</li>`).join('');\n",
            "page.innerHTML = '<p>' + error.message + '</p>';\n",
            "const html = `<p>${input.value}</p>`;\npage.innerHTML = html;\n",
            "document.write(`<p>${location.hash}</p>`);\n",
            "function f(name) {\n  page.innerHTML = name;\n}\n",
            "document.write(name);\n",
            "page.innerHTML = post.body;\n",
            "const text = user.bio;\npage.innerHTML = text;\n",
        ],
    );
    assert_silent(
        "a.ts",
        HTML,
        &[
            "page.innerHTML = '';\n",
            "page.innerHTML = render(view);\n",
            "page.innerHTML = `<p>${count}</p>`;\n",
            "page.textContent = `<${user.name}>`;\n",
            "page.innerHTML = html;\n",
            "page.innerHTML = content;\n",
            "page.innerHTML = view.html;\n",
            "const text = render(view);\npage.innerHTML = text;\n",
        ],
    );
    assert_fires(
        "a.svelte",
        HTML,
        &["<p>{@html post.body}</p>\n", "{@html data.user.name}\n"],
    );
    assert_silent(
        "a.svelte",
        HTML,
        &[
            "{@html data.html}\n",
            "{@html body}\n",
            "{@html clean(post.body)}\n",
            "{post.body}\n",
            "<script>\n  const a = '{@html post.body}';\n</script>\n{a}\n",
        ],
    );
}
