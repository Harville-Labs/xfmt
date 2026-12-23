use crate::support::{assert_fires, assert_silent, lint};

fn check(rule: &str, broken: &[&str], fine: &[&str]) {
    assert_fires("a.py", rule, broken);
    assert_silent("a.py", rule, fine);
}

#[test]
fn same_operands() {
    check(
        "same-operands",
        &[
            "x = a.b == a.b\n",
            "x = a.b != a.b\n",
            "x = a < a\n",
            "x = a in b and a in b\n",
            "if c or a[0] or a[0]:\n    pass\n",
            "x = (a and a)\n",
        ],
        &[
            "x = a != a\n",
            "x = a.b == a.c\n",
            "x = a.b == a.b.c\n",
            "x = c.a.b == a.b\n",
            "x = a.b == a.b[0]\n",
            "x = a() and a()\n",
            "x = (a := b[0]) and (a := b[0])\n",
            "x = [a(b)] and [a(b)]\n",
            "x = not a and a\n",
            "x = a in b and a in b.c\n",
            "x = b == a and a\n",
        ],
    );
    assert_silent("test_a.py", "same-operands", &["assert a.b == a.b\n"]);
}

#[test]
fn constant_condition() {
    check(
        "constant-condition",
        &[
            "if 0:\n    a()\n",
            "if a:\n    b()\nelif 'yy':\n    c()\n",
            "while False:\n    a()\n",
            "if a == 'b' or 'c':\n    d()\n",
        ],
        &[
            "while True:\n    a()\n",
            "if True:\n    a()\n",
            "while 1:\n    a()\n",
            "while False:\n    yield None\n",
            "if a == 'b' or '':\n    d()\n",
            "if a in (0 or 1, b):\n    d()\n",
            "if a == b or 'c' == d:\n    e()\n",
            "a = b or 'c'\n",
        ],
    );
}

#[test]
fn duplicate_condition() {
    check(
        "duplicate-case",
        &[
            "if a == 1:\n    b()\nelif a == 2:\n    c()\nelif a == 1:\n    d()\n",
            "if a:\n    if b:\n        c()\nelif a:\n    d()\n",
        ],
        &[
            "if a:\n    b()\nif a:\n    c()\n",
            "if a:\n    b()\nelif c:\n    if a:\n        d()\n",
            "if a:\n    b()\nelif a.c:\n    d()\n",
            "if (a := b()):\n    c()\nelif (a := b()):\n    d()\n",
        ],
    );
}

#[test]
fn useless_catch() {
    check(
        "useless-catch",
        &[
            "try:\n    a()\nexcept B:\n    raise\n",
            "try:\n    a()\nexcept B as e:\n    raise e\nfinally:\n    c()\n",
            "try:\n    a()\nexcept (B, C):\n    raise\nexcept D:\n    raise\n",
        ],
        &[
            "try:\n    a()\nexcept B:\n    raise\nexcept C:\n    d()\n",
            "try:\n    a()\nexcept C:\n    d()\nexcept B:\n    raise\n",
            "try:\n    a()\nexcept B as e:\n    raise C from e\n",
            "try:\n    a()\nexcept B as e:\n    raise e.c\n",
            "try:\n    a()\nexcept B:\n    c()\n    raise\n",
        ],
    );
}

#[test]
fn missing_raise() {
    check(
        "missing-raise",
        &["ValueError('a')\n", "if a:\n    MyException(a, b)\n"],
        &[
            "raise ValueError('a')\n",
            "a = ValueError('a')\n",
            "a.AddError(b)\n",
            "ValueError('a').add_note('b')\n",
            "handle_Error(a)\n",
        ],
    );
}

#[test]
fn raised_text() {
    check(
        "raised-text",
        &["raise 'a'\n", "raise('a')\n", "raise f'{a}'\n"],
        &["raise A('a')\n", "raise\n", "raise ('a', B)[1]\n"],
    );
}

#[test]
fn missing_interpolation() {
    check(
        "missing-interpolation",
        &[
            "def f(a):\n    raise ValueError('no {a}')\n",
            "def f(a):\n    print('no {a.b!r:>3}')\n",
            "def f(a):\n    logger.info('no {a}')\n",
            "def f(a):\n    raise b.CustomError(\n        f'{a} '\n        'no {a}'\n    )\n",
        ],
        &[
            "def f(a):\n    raise ValueError(f'no {a}')\n",
            "def f(a):\n    raise ValueError('no {a}'.format(a=a))\n",
            "def f(a):\n    raise ValueError('no {b}')\n",
            "def f(a):\n    raise self.invalid('no {a}')\n",
            "def f(a):\n    print('{{a}}')\n",
            "def f(name):\n    print('pass {name: value}')\n",
        ],
    );
}

#[test]
fn format_arguments() {
    check(
        "format-arguments",
        &[
            "x = '%s %s' % (a,)\n",
            "x = 'a' % b\n",
            "x = '{} {}'.format(a)\n",
            "x = '{0} {0}'.format(a, b)\n",
            "x = '{a}'.format(b=c)\n",
            "logger.info('a:', b)\n",
            "logging.error('%s', a, b)\n",
        ],
        &[
            "x = '%s %s' % (a, b)\n",
            "x = '%s %s' % a\n",
            "x = '%(a)s' % b\n",
            "x = '%s' % (a)\n",
            "x = '%s %s' % (*a,)\n",
            "x = '%s 100%%' % a\n",
            "x = '{} {}'.format(*a)\n",
            "x = '{} {b}'.format(a, b=c)\n",
            "x = '{:{}}'.format(a, b)\n",
            "x = '{a}'.format(**b)\n",
            "x = f'{y}' % b\n",
            "logger.info('%s', a, exc_info=True)\n",
            "logger.info('{}', a)\n",
            "canvas.info('a:', b)\n",
        ],
    );
}

#[test]
fn loop_mutation() {
    check(
        "loop-mutation",
        &[
            "for a in b:\n    if a:\n        b.remove(a)\n",
            "for a in b.c.keys():\n    del b.c[a]\n",
            "for a, d in b.items():\n    b.pop(a)\n",
        ],
        &[
            "for a in b:\n    if a:\n        b.remove(a)\n        break\n",
            "for a in b:\n    if a:\n        b.remove(a)\n        return\n",
            "for a in list(b):\n    b.remove(a)\n",
            "for a in b:\n    b.c.remove(a)\n",
            "for a in b:\n    del b[a][0]\n",
            "for a in b.copy():\n    b.remove(a)\n",
            "for a in b:\n    pass\nb.remove(c)\n",
        ],
    );
}

#[test]
fn loop_closure() {
    check(
        "loop-closure",
        &[
            "for a in b:\n    c.append(lambda: a)\n",
            "for a in b:\n    c[a] = lambda x: x + a\n",
            "x = [lambda y: y + a for a in b]\n",
        ],
        &[
            "for a in b:\n    c.append(lambda a=a: a)\n",
            "for a in b:\n    c.append(lambda x: x.a)\n",
            "for a in b:\n    c(lambda: a)\n",
            "c.append(lambda: a)\n",
            "for a in b:\n    def f():\n        c.append(lambda: a)\n",
        ],
    );
}

#[test]
fn unclosed_file() {
    check(
        "unclosed-file",
        &[
            "x = open(a).read()\n",
            "x = json.load(open(a, 'rb'))\n",
            "pickle.dump(x[0], open(a, 'wb'))\n",
        ],
        &[
            "with open(a) as f:\n    x = f.read()\n",
            "f = open(a)\n",
            "x = a.open(b).read()\n",
            "with closing(open(a)) as f:\n    x = f\n",
        ],
    );
}

#[test]
fn strip_characters() {
    check(
        "strip-characters",
        &["x = a.lstrip('data:')\n", "x = a.rstrip('.tar.gz')\n"],
        &[
            "x = a.strip()\n",
            "x = a.strip(' \\n')\n",
            "x = a.strip('()[]')\n",
            "x = a.lstrip('0x')\n",
            "x = a.strip('abc')\n",
            "x = a.removeprefix('data:')\n",
        ],
    );
}

#[test]
fn blocking_request() {
    check(
        "blocking-request",
        &["async def f():\n    return requests.get(a)\n"],
        &[
            "def f():\n    return requests.get(a)\n",
            "async def f():\n    return await g(lambda: requests.get(a))\n",
            "async def f():\n    return await client.get(a)\n",
            "async def f():\n    return httpx.AsyncClient()\n",
        ],
    );
}

#[test]
fn a_constant_condition_is_reported_once() {
    let source = "if False:\n    pass\nelif False:\n    pass\n";
    let expected = [("constant-condition", 1), ("constant-condition", 3)];
    assert_eq!(lint("a.py", source), expected);
}
