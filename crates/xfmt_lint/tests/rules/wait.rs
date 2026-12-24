use crate::support::{assert_fires, assert_silent};

const RULE: &str = "fixed-wait";

fn script(title: &str, body: &str) -> String {
    format!("test('{title}', async () => {{\n  start();\n  {body}\n}});\n")
}

fn python(body: &str) -> String {
    format!("def test_saves():\n    start()\n    {body}\n")
}

#[test]
fn a_test_that_waits_a_fixed_time_and_then_checks_is_reported() {
    let check = "expect(rows).toHaveLength(2);";
    for wait in [
        "await sleep(100);",
        "await page.waitForTimeout(500);",
        "await new Promise((resolve) => setTimeout(resolve, 80));",
        "await sleep(100);\n  const rows = list();",
    ] {
        let source = script("saves", &format!("{wait}\n  {check}"));
        assert_fires("a.test.ts", RULE, &[&source]);
        assert_silent("a.ts", RULE, &[&source]);
    }
    let twice = "await sleep(100);\n  add();\n  await sleep(100);\n  expect(rows).toEqual([1]);";
    assert_fires("a.test.ts", RULE, &[&script("saves", twice)]);
    assert_fires(
        "test_a.py",
        RULE,
        &[
            &python("time.sleep(2)\n    assert rows == [1]"),
            &python("time.sleep(0.5)\n    assert saved"),
        ],
    );
    let waits =
        "async def test_saves():\n    start()\n    await asyncio.sleep(1)\n    assert saved\n";
    assert_fires("test_a.py", RULE, &[waits]);
}

#[test]
fn a_wait_that_lets_others_run_or_polls_is_fine() {
    let silent = [
        "await sleep(0);\n  expect(rows).toEqual([1]);",
        "await sleep(1);\n  expect(rows).toEqual([1]);",
        "while (!isDone()) {\n    await sleep(50);\n  }\n  expect(rows).toEqual([1]);",
        "for (let i = 0; i < 9 && !isDone(); i++) await sleep(50);\n  expect(rows).toEqual([1]);",
        "vi.useFakeTimers();\n  await sleep(50);\n  expect(rows).toEqual([1]);",
        "await sleep(50);\n  stop();",
    ];
    for body in silent {
        assert_silent("a.test.ts", RULE, &[&script("saves", body)]);
    }
    let polls = "for _ in range(9):\n        time.sleep(1)\n    assert saved";
    let yields = "time.sleep(0)\n    assert saved";
    assert_silent("test_a.py", RULE, &[&python(polls), &python(yields)]);
}

#[test]
fn a_wait_that_shows_that_nothing_happens_is_fine() {
    let silent = [
        "await sleep(50);\n  expect(send).not.toHaveBeenCalled();",
        "await sleep(50);\n  expect(rows).toHaveLength(0);",
        "await finished();\n  await sleep(50);\n  expect(rows).toHaveLength(1);",
        "const seen = count();\n  await sleep(50);\n  expect(count()).toBe(seen);",
        "expect(names()).toEqual(['a']);\n  save();\n  await sleep(50);\n  expect(names()).toEqual(['a']);",
    ];
    for body in silent {
        assert_silent("a.test.ts", RULE, &[&script("saves", body)]);
    }
    let body = "await sleep(50);\n  expect(rows).toEqual([1]);";
    for title in [
        "does not save",
        "never saves",
        "keeps the row",
        "expires after a delay",
    ] {
        assert_silent("a.test.ts", RULE, &[&script(title, body)]);
    }
    let nothing = python("time.sleep(1)\n    assert not saved");
    assert_silent("test_a.py", RULE, &[&nothing]);
}
