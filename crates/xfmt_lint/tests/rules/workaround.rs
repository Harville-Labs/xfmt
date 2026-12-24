use std::fs;

use tempfile::TempDir;
use xfmt_lint::Linter;

use crate::support::{assert_fires, assert_silent, findings_of};

#[test]
fn production_code_that_asks_for_a_test_run_is_reported() {
    let rule = "test-only-branch";
    assert_fires(
        "a.py",
        rule,
        &[
            "import os\n\nif \"PYTEST_CURRENT_TEST\" in os.environ:\n    send = None\n",
            "import sys\n\nIS_TEST = \"pytest\" in sys.modules\n",
        ],
    );
    assert_fires(
        "a.ts",
        rule,
        &[
            "if (process.env.NODE_ENV === 'test') {\n  skip();\n}\n",
            "if (process.env.VITEST) {\n  skip();\n}\n",
            "if (import.meta.env.MODE === 'test') {\n  skip();\n}\n",
        ],
    );
    assert_silent(
        "a.ts",
        rule,
        &["if (process.env.NODE_ENV === 'production') {\n  minify();\n}\n"],
    );
    let asks = "if (process.env.NODE_ENV === 'test') {\n  skip();\n}\n";
    for path in [
        "a.test.ts",
        "vitest.config.ts",
        "babel.config.js",
        "tests/a.ts",
    ] {
        assert_silent(path, rule, &[asks]);
    }
}

#[test]
fn hiding_every_warning_is_reported() {
    let rule = "suppression";
    assert_fires(
        "a.py",
        rule,
        &[
            "import warnings\n\nwarnings.filterwarnings(\"ignore\")\n",
            "import warnings\n\nwarnings.simplefilter(\"ignore\")\n",
        ],
    );
    let silent = [
        "import warnings\n\nwarnings.filterwarnings(\"ignore\", category=DeprecationWarning)\n",
        "import warnings\n\nwarnings.filterwarnings(\"ignore\", message=\"old\")\n",
        "import warnings\n\nwarnings.filterwarnings(\"error\")\n",
    ];
    assert_silent("a.py", rule, &silent);
    let hides = "import warnings\n\nwarnings.filterwarnings(\"ignore\")\n";
    assert_silent("tests/test_a.py", rule, &[hides]);
}

#[test]
fn replacing_a_function_of_a_module_is_reported() {
    let rule = "patched-module";
    let own = "import json\n\n\ndef dumps(value):\n    return str(value)\n\n\n";
    assert_fires(
        "a.py",
        rule,
        &[
            "import json\n\njson.dumps = lambda value: str(value)\n",
            &format!("{own}json.dumps = dumps\n"),
        ],
    );
    assert_silent(
        "a.py",
        rule,
        &[
            "import torch\n\ntorch.backends.cudnn.benchmark = True\n",
            "import sys\n\nsys.excepthook = lambda *error: None\n",
            "import warnings\n\nwarnings.showwarning = lambda *warning: None\n",
            "client.send = lambda value: None\n",
            "import json\n\n\nclass A:\n    def size(self):\n        return 1\n\n\ndef f(size):\n    json.size = size\n",
        ],
    );
    let patch = "import json\n\njson.dumps = lambda value: str(value)\n";
    assert_silent("tests/test_a.py", rule, &[patch]);
}

#[test]
fn a_package_that_changes_the_import_path_is_reported() {
    let folder = TempDir::new().unwrap();
    for name in ["app", "scripts"] {
        fs::create_dir(folder.path().join(name)).unwrap();
    }
    fs::write(folder.path().join("app/__init__.py"), "").unwrap();
    let count = |name: &str, line: &str| {
        let source = format!("import os\nimport sys\n\nHERE = os.path.dirname(__file__)\n{line}\n");
        let path = folder.path().join(name);
        let mut linter = Linter::default();
        let found = findings_of(&mut linter, path.to_str().unwrap(), &source);
        let found = found
            .iter()
            .filter(|found| found.rule.name() == "import-path");
        found.count()
    };
    assert_eq!(count("app/a.py", "sys.path.insert(0, HERE)"), 1);
    assert_eq!(count("app/a.py", "sys.path.append(\"..\")"), 1);
    assert_eq!(count("app/a.py", "sys.path.insert(0, options.folder)"), 0);
    assert_eq!(count("app/a.py", "print(sys.path, HERE)"), 0);
    assert_eq!(count("scripts/a.py", "sys.path.insert(0, HERE)"), 0);
}

#[test]
fn outside_data_that_only_claims_a_type_is_reported() {
    let rule = "untyped-escape";
    assert_fires(
        "a.ts",
        rule,
        &[
            "const user = JSON.parse(text) as User;\n",
            "const user = (await response.json()) as User;\n",
        ],
    );
    assert_silent(
        "a.ts",
        rule,
        &[
            "const user: unknown = JSON.parse(text);\n",
            "const user = JSON.parse(text) as unknown;\n",
            "const user = JSON.parse(text) as Record<string, unknown>;\n",
            "const user = JSON.parse(text) as Partial<User>;\n",
            "const user = JSON.parse(text) as { name?: string; age?: number };\n",
            "const user = User.parse(JSON.parse(text));\n",
        ],
    );
    assert_silent(
        "a.test.ts",
        rule,
        &["const user = JSON.parse(text) as User;\n"],
    );
    let import = "from typing import Any, cast\n\n";
    assert_fires("a.py", rule, &[&format!("{import}user = cast(Any, row)\n")]);
    assert_silent(
        "a.py",
        rule,
        &[&format!("{import}user = cast(User, row)\n")],
    );
}

#[test]
fn code_that_is_switched_off_is_reported() {
    let rule = "constant-condition";
    assert_fires(
        "a.ts",
        rule,
        &[
            "if (false) {\n  send();\n}\n",
            "if (0) {\n  send();\n}\n",
            "const isOn = false && isReady();\n",
        ],
    );
    assert_silent(
        "a.ts",
        rule,
        &[
            "code.if(false);\n",
            "if (isOff === false && isReady()) {\n  send();\n}\n",
            "if (count === 0) {\n  send();\n}\n",
            "do {\n  send();\n} while (false);\n",
        ],
    );
    assert_fires(
        "a.py",
        rule,
        &[
            "if False and is_ready():\n    send()\n",
            "if 0:\n    send()\n",
        ],
    );
    assert_silent("a.py", rule, &["if TYPE_CHECKING:\n    import b\n"]);
}

#[test]
fn a_retry_without_a_limit_or_a_wait_is_reported() {
    let rule = "endless-retry";
    let python = |handler: &str| {
        format!(
            "def fetch(client):\n    while True:\n        try:\n            return client.get()\n        except ConnectionError:\n            {handler}\n"
        )
    };
    let script = |handler: &str| {
        format!(
            "async function load() {{\n  while (true) {{\n    try {{\n      return await get();\n    }} catch (error) {{\n      {handler}\n    }}\n  }}\n}}\n"
        )
    };
    assert_fires("a.py", rule, &[&python("continue"), &python("pass")]);
    assert_fires(
        "a.ts",
        rule,
        &[&script("continue;"), &script("console.warn(error);")],
    );
    assert_silent("a.py", rule, &[&python("time.sleep(1)"), &python("raise")]);
    assert_silent(
        "a.ts",
        rule,
        &[&script("await sleep(100);"), &script("throw error;")],
    );
    let limited = python("continue").replace("while True", "for _ in range(3)");
    assert_silent("a.py", rule, &[&limited]);
    let queue = python("continue").replace("ConnectionError", "queue.Empty");
    assert_silent("a.py", rule, &[&queue]);
}

#[test]
fn a_chain_of_guessed_attributes_is_reported() {
    let rule = "guessed-attribute";
    let get = |object: &str, name: &str| format!("getattr({object}, \"{name}\", None)");
    let chain = |parts: &[String]| format!("name = {}\n", parts.join(" or "));
    let three = [get("a", "name"), get("a", "title"), get("a", "label")];
    assert_fires("a.py", rule, &[&chain(&three)]);
    let objects = [get("a", "name"), get("b", "name"), get("c", "name")];
    assert_silent("a.py", rule, &[&chain(&three[..2]), &chain(&objects)]);
}
