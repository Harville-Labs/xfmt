use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, findings};

const RULE: &str = "hidden-failure";

#[test]
fn a_python_failure_that_becomes_an_empty_value_is_reported() {
    for handler in [
        "except Exception as error:\n        logger.error(\"a: %s\", error)\n        return []\n",
        "except Exception:\n        logger.exception(\n            \"a\",\n        )\n        return {}\n",
        "except:\n        print(\"a\")\n        traceback.print_exc()\n        return \"\"\n",
    ] {
        assert_fires(
            "a.py",
            RULE,
            &[&format!(
                "def load(a):\n    try:\n        return read(a)\n    {handler}"
            )],
        );
    }
    assert_fires(
        "a.py",
        RULE,
        &[
            "def find(a):\n    if not a:\n        return None\n    try:\n        return read(a)\n    except Exception as error:\n        logger.error(error)\n        return None\n",
            "def find(a):\n    try:\n        b = read(a)\n    except Exception as error:\n        logger.error(error)\n        return None\n    if not b:\n        return None\n    return b\n",
        ],
    );
}

#[test]
fn a_python_failure_that_the_caller_can_see_is_left_alone() {
    for handler in [
        "except KeyError as error:\n        logger.error(error)\n        return []\n",
        "except Exception as error:\n        logger.error(error)\n        raise\n",
        "except Exception as error:\n        logger.error(error)\n        return default(a)\n",
        "except Exception as error:\n        logger.error(error)\n        return None\n",
        "except Exception as error:\n        logger.debug(error)\n        return []\n",
        "except Exception as error:\n        rollback(error)\n        return []\n",
        "except Exception as error:\n        # The page works without the list.\n        logger.error(error)\n        return []\n",
        "except Exception as error:\n        logger.error(error)\n        return False\n",
    ] {
        assert_silent(
            "a.py",
            RULE,
            &[&format!(
                "def load(a):\n    try:\n        return read(a)\n    {handler}"
            )],
        );
    }
    for name in [
        "main",
        "safe_load",
        "handle_load",
        "load_cached",
        "try_load",
    ] {
        assert_silent(
            "a.py",
            RULE,
            &[&format!(
                "def {name}(a):\n    try:\n        return read(a)\n    except Exception as error:\n        logger.error(error)\n        return []\n"
            )],
        );
    }
}

#[test]
fn a_typescript_failure_that_becomes_an_empty_value_is_reported() {
    assert_fires(
        "a.ts",
        RULE,
        &[
            "async function load(id: string) {\n  try {\n    return await read(id);\n  } catch (error) {\n    console.error('a', error);\n    return [];\n  }\n}\n",
            "async function load(id: string) {\n  if (!id) return null;\n  try {\n    return await read(id);\n  } catch {\n    console.error('a');\n    return null;\n  }\n}\n",
        ],
    );
    assert_silent(
        "a.ts",
        RULE,
        &[
            "async function load(id: string) {\n  try {\n    return await read(id);\n  } catch (error) {\n    console.error('a', error);\n    return null;\n  }\n}\n",
            "function load(text: string) {\n  if (!text) return null;\n  try {\n    return JSON.parse(text);\n  } catch (error) {\n    console.error('a', error);\n    return null;\n  }\n}\n",
            "function load(text: string) {\n  try {\n    return read(text);\n  } catch (error) {\n    console.error('a', error);\n    throw error;\n  }\n}\n",
        ],
    );
}

#[test]
fn a_typed_catch_is_reported_only_when_it_takes_everything() {
    let java = |caught: &str| {
        format!(
            "class A {{\n  List<B> load() {{\n    try {{\n      return read();\n    }} catch ({caught} e) {{\n      log.error(\"a\", e);\n      return Collections.emptyList();\n    }}\n  }}\n}}\n"
        )
    };
    assert_fires("A.java", RULE, &[&java("Exception")]);
    assert_silent("A.java", RULE, &[&java("IOException")]);
    assert_fires(
        "a.kt",
        RULE,
        &[
            "fun load(): List<B> {\n  try {\n    return read()\n  } catch (e: Exception) {\n    println(e)\n    return emptyList()\n  }\n}\n",
        ],
    );
    assert_fires(
        "a.cs",
        RULE,
        &[
            "class A {\n  string Load() {\n    try {\n      return Read();\n    } catch (Exception e) {\n      logger.LogError(e, \"a\");\n      return \"\";\n    }\n  }\n}\n",
        ],
    );
}

#[test]
fn many_handlers_take_linear_time() {
    let started = Instant::now();
    for (path, part) in [
        ("a.py", "except Exception:\n print(a)\n return None\n"),
        ("a.py", "except: print("),
        ("a.py", "except: a."),
        ("a.ts", "catch { console.log(a); return null }\n"),
        ("a.ts", "catch { console.log("),
        ("a.ts", "catch { a.a."),
    ] {
        findings(path, &part.repeat(10_000));
        findings(path, part);
    }
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[test]
fn an_async_function_ends_where_the_next_one_starts() {
    let load = "    async def load(self, a):\n        try:\n            return read(a)\n        except Exception:\n            logger.exception(\"a\")\n            return None\n";
    let find = "    async def find(self, a):\n        if not a:\n            return None\n        return a\n\n";
    assert_silent("a.py", RULE, &[&format!("class A:\n{find}{load}")]);
    let both = load.replace(
        "        try:",
        "        if not a:\n            return None\n        try:",
    );
    assert_fires("a.py", RULE, &[&format!("class A:\n{find}{both}")]);
}
