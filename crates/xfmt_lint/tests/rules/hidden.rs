use crate::support::{assert_fires, assert_silent};

const HIDDEN: &str = "swallowed-error";
const WORK: &str = "    a = read()\n    b = parse(a)\n    c = clean(b)\n    return c\n";

fn python(handler: &str) -> String {
    format!("try:\n{WORK}{handler}")
}

fn assert_python(handler: &str, fires: bool) {
    let source = python(handler);
    if fires {
        assert_fires("a.py", HIDDEN, &[&source]);
    } else {
        assert_silent("a.py", HIDDEN, &[&source]);
    }
}

#[test]
fn an_empty_value_in_place_of_any_error_is_reported() {
    for handler in [
        "except Exception:\n    return None\n",
        "except:\n    return\n",
        "except Exception as error:\n    return []\nrun()\n",
        "except (ValueError, Exception):\n    return {}\n",
        "except BaseException: return ''\n",
        "except Exception:\n    result = None\n",
        "except Exception:\n    self.a, b = None, 0\n",
        "except KeyError:\n    raise\nexcept Exception:\n    return -1",
    ] {
        assert_python(handler, true);
    }
    for handler in [
        "except ValueError:\n    return None\n",
        "except Exception:\n    log.exception('a')\n    return None\n",
        "except Exception as error:\n    return error\n",
        "except Exception:\n    return False\n",
        "except Exception:\n    return default()\n",
        "except Exception:\n    return None  # The page works without it.\n",
        "except Exception:\n    # The page works without it.\n    return None\n",
        "except Exception:\n    raise\n",
    ] {
        assert_python(handler, false);
    }
}

#[test]
fn a_try_that_asks_one_question_may_answer_with_nothing() {
    assert_silent(
        "a.py",
        HIDDEN,
        &[
            "try:\n    a = parse(b)\nexcept Exception:\n    a = None\n",
            "try:\n    run(\n        a,\n        b,\n        c,\n        d,\n    )\nexcept Exception:\n    a = None\n",
            "try:\n    import jax\n    a = jax.a()\n    b = a.b()\n    c = b.c()\nexcept Exception:\n    c = None\n",
        ],
    );
}

#[test]
fn an_item_that_is_skipped_for_any_error_is_reported() {
    assert_fires(
        "a.py",
        HIDDEN,
        &["for a in b:\n    try:\n        run(a)\n    except Exception:\n        continue\n"],
    );
    assert_silent(
        "a.py",
        HIDDEN,
        &[
            "for a in b:\n    try:\n        run(a)\n    except KeyError:\n        continue\n",
            "for a in b:\n    try:\n        run(a)\n    except Exception:\n        print(a)\n        continue\n",
        ],
    );
}

#[test]
fn languages_that_name_the_error_they_catch_are_checked() {
    let body = "A a = read();\nB b = parse(a);\nC c = clean(b);\nreturn c;\n";
    for (path, handler, fires) in [
        ("A.java", "catch (Exception e) { return null; }", true),
        ("A.java", "catch (IOException e) { return null; }", false),
        ("A.java", "catch (Exception e) { return e; }", false),
        ("A.cs", "catch { return null; }", true),
        ("A.cs", "catch (Exception) { value = null; }", true),
        (
            "A.cs",
            "catch (Exception e) when (e.Code == 1) { return null; }",
            false,
        ),
        ("A.kt", "catch (e: Throwable) { return emptyList() }", true),
        ("a.ts", "catch { return null; }", false),
        ("a.cc", "catch (...) { return 0; }", false),
    ] {
        let source = format!("try {{\n{body}}} {handler}\n");
        if fires {
            assert_fires(path, HIDDEN, &[&source]);
        } else {
            assert_silent(path, HIDDEN, &[&source]);
        }
    }
}

#[test]
fn a_request_without_a_timeout_is_reported() {
    const RULE: &str = "missing-timeout";
    assert_fires(
        "a.py",
        RULE,
        &[
            "import requests\nrequests.get(url)\n",
            "import requests\nrequests.post(url, json={'timeout': 1})\n",
            "import requests\nrequests.get(url, timeout=None)\n",
        ],
    );
    let silent = [
        "import requests\nrequests.get(url, timeout=5)\n",
        "import requests\nrequests.get(url, **options)\n",
        "import requests\nrequests.Session()\n",
        "requests = {}\nrequests.get(key)\n",
        "import httpx\nhttpx.get(url)\n",
    ];
    assert_silent("a.py", RULE, &silent);
    assert_silent("test_a.py", RULE, &["import requests\nrequests.get(url)\n"]);
}
