mod common;

use common::formats;

#[test]
fn spaces_follow_what_an_operator_does() {
    let cases = [
        ("x=1", "x = 1\n"),
        ("x = - 1 if a<b else~b", "x = -1 if a < b else ~b\n"),
        ("f(a = 1,* b,** c)", "f(a=1, *b, **c)\n"),
        (
            "def f(a:int=1,b=2)->int: pass",
            "def f(a: int = 1, b=2) -> int:\n    pass\n",
        ),
        ("x[a+1 :]; x[a : b]", "x[a + 1 :]\nx[a:b]\n"),
        (
            "x = a ** b + f(a) ** 2 + a.b ** -c",
            "x = a**b + f(a) ** 2 + a.b**-c\n",
        ),
        ("lambda  x,y = 1 : x", "lambda x, y=1: x\n"),
        ("print ( a , end = '' )", "print(a, end=\"\")\n"),
        ("if (a := b) : pass", "if a := b:\n    pass\n"),
        ("from . import(a)", "from . import a\n"),
    ];
    for (source, expected) in cases {
        formats(source, expected);
    }
}

#[test]
fn literals_take_one_form() {
    let cases = [
        ("x = 'a'", "x = \"a\"\n"),
        ("x = 'a\"b'", "x = 'a\"b'\n"),
        ("x = 'it\\'s'", "x = \"it's\"\n"),
        (
            "x = U'a' + F'{b}' + RB'c'",
            "x = \"a\" + f\"{b}\" + Rb\"c\"\n",
        ),
        (
            "x = 0XaB + 1E5 + .5 + 5. + 1J",
            "x = 0xAB + 1e5 + 0.5 + 5.0 + 1j\n",
        ),
        ("x = f'{a:<{b[\"c\"]}}'", "x = f\"{a:<{b['c']}}\"\n"),
        ("x = f'{a[\"b\"]}'", "x = f\"{a['b']}\"\n"),
    ];
    for (source, expected) in cases {
        formats(source, expected);
    }
}

#[test]
fn long_brackets_open_one_level_at_a_time() {
    let arguments = "first_argument_name, second_argument_name, third_argument_name";
    formats(
        &format!("result = some_function({arguments}, fourth_argument)"),
        &format!("result = some_function(\n    {arguments}, fourth_argument\n)\n"),
    );
    let wide = format!("{arguments}, {arguments}");
    let exploded = wide.replace(", ", ",\n    ");
    formats(
        &format!("result = some_function({wide})"),
        &format!("result = some_function(\n    {exploded},\n)\n"),
    );
}

#[test]
fn a_last_comma_keeps_one_element_per_line() {
    formats("x = [1, 2,]", "x = [\n    1,\n    2,\n]\n");
    formats("x = [\n  1, 2]", "x = [1, 2]\n");
    formats("x = (1,)", "x = (1,)\n");
}

#[test]
fn a_sole_bracketed_item_shares_its_line_with_the_brackets_around_it() {
    formats(
        "frame = pd.DataFrame({'first': [1, 2, 3], 'second': [4, 5, 6], 'third': [7, 8, 9], 'fourth': [1000, 1100, 1200, 1300]})",
        "frame = pd.DataFrame({\n    \"first\": [1, 2, 3],\n    \"second\": [4, 5, 6],\n    \"third\": [7, 8, 9],\n    \"fourth\": [1000, 1100, 1200, 1300],\n})\n",
    );
}

#[test]
fn long_conditions_and_chains_break_before_their_operators() {
    let name = "a_rather_long_condition_name";
    formats(
        &format!("if {name} and {name} and {name} and {name}: pass"),
        &format!(
            "if (\n    {name}\n    and {name}\n    and {name}\n    and {name}\n):\n    pass\n"
        ),
    );
    formats(
        "x = (session.query(models.Customer.id).filter(models.Customer.account_id == 10000).filter(models.Customer.email == mail).count())",
        "x = (\n    session.query(models.Customer.id)\n    .filter(models.Customer.account_id == 10000)\n    .filter(models.Customer.email == mail)\n    .count()\n)\n",
    );
}

#[test]
fn strings_that_python_joins_share_a_line_when_they_fit() {
    formats("x = ('a' 'b')", "x = \"ab\"\n");
    let half = "a".repeat(60);
    formats(
        &format!("f('{half}' '{half}')"),
        &format!("f(\n    \"{half}\"\n    \"{half}\"\n)\n"),
    );
}

#[test]
fn blank_lines_set_definitions_apart() {
    formats(
        "import os\nx = 1\ndef f(): pass\nclass A:\n\n    def g(self): pass\n    def h(self): pass\ny = 1\n\n\n\n\nz = 2",
        "import os\n\nx = 1\n\n\ndef f():\n    pass\n\n\nclass A:\n    def g(self):\n        pass\n\n    def h(self):\n        pass\n\n\ny = 1\n\n\nz = 2\n",
    );
}

#[test]
fn docstrings_are_indented_with_their_block() {
    formats(
        "def f():\n  '''  Does it.\n\n     More.\n  '''\n  return 1",
        "def f():\n    \"\"\"Does it.\n\n    More.\n    \"\"\"\n    return 1\n",
    );
}

#[test]
fn bodies_that_are_only_an_ellipsis_stay_on_the_header() {
    formats(
        "def f(): ...\ndef g():\n    ...",
        "def f(): ...\ndef g(): ...\n",
    );
}

#[test]
fn soft_keywords_are_keywords_only_where_python_reads_them_so() {
    formats(
        "match = 1\nmatch(x)\ntype = 2\nmatch x:\n  case [a,b]: pass\ntype A=int",
        "match = 1\nmatch(x)\ntype = 2\nmatch x:\n    case [a, b]:\n        pass\ntype A = int\n",
    );
}

#[test]
fn a_last_comma_in_a_loop_target_opens_the_brackets_around_it() {
    formats(
        "x = [a for b, (c, d,) in e]",
        "x = [\n    a\n    for b, (\n        c,\n        d,\n    ) in e\n]\n",
    );
}

#[test]
fn a_long_value_moves_to_its_own_line_before_its_target_breaks() {
    let text = "a".repeat(90);
    formats(
        &format!("table['key'] = '{text}'"),
        &format!("table[\"key\"] = (\n    \"{text}\"\n)\n"),
    );
}
