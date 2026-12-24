use crate::support::{assert_fires, assert_silent};

const RULE: &str = "ignored-failure";

#[test]
fn a_check_whose_failure_is_dropped() {
    assert_fires(
        "a.sh",
        RULE,
        &[
            "npm test || true\n",
            "cargo test --workspace || :\n",
            "uv run pytest -q || exit 0\n",
            "cd app && npm run lint || true\n",
            "sudo make -j4 build || /bin/true\n",
            "pip install -e . 2>&1 | tail -1 || true\n",
            "npx tsc --noEmit >/dev/null 2>&1 || true\n",
        ],
    );
}

#[test]
fn a_question_or_a_cleanup_may_fail() {
    assert_silent(
        "a.sh",
        RULE,
        &[
            "grep -q a b || true\n",
            "rm a || true\ndocker rm -f a || true\nkill 1 || :\n",
            "command -v cargo || exit 0\n",
            "cargo --version || true\n",
            "npm test || status=$?\n",
            "npm test || exit 1\n",
            "if npm test || true; then echo a; fi\n",
            "pip uninstall -y a || true\n",
        ],
    );
}

#[test]
fn a_script_that_reads_the_output_or_tries_again_handles_the_failure() {
    assert_silent(
        "a.sh",
        RULE,
        &[
            "staticcheck ./... >\"$out\" || true\ncat \"$out\"\n",
            "go test -json ./... | jq . || true\n",
            "while true; do\n  make test || true\ndone\n",
        ],
    );
}

#[test]
fn a_check_after_errors_were_turned_off() {
    assert_fires("a.sh", RULE, &["set +e\nnpm test\necho done\n"]);
    assert_silent(
        "a.sh",
        RULE,
        &[
            "set +e\nnpm test\nstatus=$?\nexit $status\n",
            "set +e\nkill 1\nset -e\nnpm test\necho done\n",
            "set +e\nnpm test\n",
            "set -e\nnpm test\necho done\n",
        ],
    );
}

#[test]
fn an_option_that_skips_a_check() {
    assert_fires(
        "a.sh",
        RULE,
        &[
            "git commit --no-verify -m a\n",
            "git push --no-verify\n",
            "npm install --legacy-peer-deps\n",
            "npm ci --force\n",
            "pip install --break-system-packages a\n",
            "ruff check --exit-zero .\n",
            "npx vitest run --passWithNoTests\n",
        ],
    );
    assert_silent(
        "a.sh",
        RULE,
        &[
            "git commit -m a\n",
            "npm install -g --force npm\n",
            "npm cache clean --force\n",
            "vitest related --passWithNoTests a.ts\n",
        ],
    );
}

#[test]
fn a_workflow_whose_step_may_fail() {
    let steps = |step: &str| format!("jobs:\n  a:\n    steps:\n{step}");
    let fires = [
        "      - run: npm test || true\n",
        "      - run: |\n          cd app\n          npm test || true\n",
        "      - name: Test\n        continue-on-error: true\n        run: npm test\n",
        "      - run: npm test\n        continue-on-error: true\n      - run: ls\n",
    ];
    let silent = [
        "      - run: npm test\n",
        "      - uses: a/upload@v1\n        continue-on-error: true\n      - run: npm test\n",
        "      - id: t\n        run: npm test\n        continue-on-error: true\n      - run: exit 1\n        if: steps.t.outcome == 'failure'\n",
    ];
    for step in fires {
        assert_fires(".github/workflows/a.yml", RULE, &[&steps(step)]);
    }
    for step in silent {
        assert_silent(".github/workflows/a.yml", RULE, &[&steps(step)]);
    }
}

#[test]
fn an_image_owns_its_packages_but_not_its_failures() {
    let image = |line: &str| format!("FROM python:3.13\n{line}\n");
    assert_fires("Dockerfile", RULE, &[&image("RUN npm ci || true")]);
    let install = image("RUN pip install --break-system-packages a");
    assert_silent("Dockerfile", RULE, &[&install]);
}

#[test]
fn a_script_of_a_package() {
    assert_fires(
        "package.json",
        RULE,
        &[
            "{ \"scripts\": { \"test\": \"vitest run --passWithNoTests\" } }\n",
            "{ \"scripts\": { \"lint\": \"eslint . || true\" } }\n",
        ],
    );
    assert_silent(
        "package.json",
        RULE,
        &[
            "{ \"scripts\": { \"test\": \"vitest run\" } }\n",
            "{ \"scripts\": { \"dev\": \"vitest watch --passWithNoTests\" } }\n",
            "{ \"description\": \"eslint . || true\" }\n",
        ],
    );
}
