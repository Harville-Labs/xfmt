use crate::support::{assert_fires, assert_silent, findings_of, lint};

const WORKFLOW: &str = ".github/workflows/ci.yml";
const VERSION: &str = "unpinned-version";

#[test]
fn text_that_anyone_can_write_may_not_reach_a_shell() {
    const RULE: &str = "shell-injection";
    let steps = |step: &str| format!("jobs:\n  a:\n    steps:\n{step}");
    for step in [
        "      - run: echo \"${{ github.event.issue.title }}\"\n",
        "      - name: A\n        run: |\n          set -e\n\n          echo ${{ github.event.pull_request.body }}\n",
        "      - run: git checkout ${{ github.head_ref }}\n",
        "      - run: echo '${{ github.event.commits[0].message }}'\n",
        "      - uses: actions/github-script@v7\n        with:\n          script: |\n            log(`${{ toJSON(github.event.comment.body) }}`)\n",
    ] {
        assert_fires(WORKFLOW, RULE, &[&steps(step)]);
        assert_fires("action.yml", RULE, &[&steps(step)]);
        assert_silent("notes.yml", RULE, &[&steps(step)]);
    }
    for step in [
        "      - env:\n          TITLE: ${{ github.event.issue.title }}\n        run: echo \"$TITLE\"\n",
        "      - run: |\n          echo a\n        env:\n          TITLE: ${{ github.event.issue.title }}\n",
        "      - run: echo ${{ github.event.pull_request.number }} ${{ github.sha }}\n",
        "      - run: echo ${{ contains(github.event.comment.body, 'a') }}\n",
        "      - if: github.event.comment.body == 'a'\n        run: echo a\n",
        "      - run: echo ${{ github.event.issue.title\n",
    ] {
        assert_silent(WORKFLOW, RULE, &[&steps(step)]);
    }
}

#[test]
fn a_workflow_with_secrets_may_not_check_out_a_pull_request() {
    const RULE: &str = "untrusted-checkout";
    let workflow = |on: &str, job: &str, checkout: &str| {
        format!(
            "{on}\njobs:\n  a:\n{job}    steps:\n      - uses: actions/checkout@v4\n        with:\n          ref: {checkout}\n"
        )
    };
    let head = "${{ github.event.pull_request.head.sha }}";
    for source in [
        workflow("on: pull_request_target", "", head),
        workflow("on:\n  pull_request_target:\n    types: [opened]", "", head),
        workflow(
            "on:\n  - pull_request_target",
            "",
            "refs/pull/${{ github.event.number }}/merge",
        ),
    ] {
        assert_fires(WORKFLOW, RULE, &[&source]);
    }
    for source in [
        workflow("on: pull_request", "", head),
        workflow("on: pull_request_target", "", "main"),
        workflow("on: pull_request_target", "    environment: review\n", head),
        workflow("on: pull_request # not pull_request_target", "", "main"),
    ] {
        assert_silent(WORKFLOW, RULE, &[&source]);
    }
}

#[test]
fn an_action_named_by_a_branch_is_reported() {
    assert_fires(
        WORKFLOW,
        VERSION,
        &[
            "      - uses: a/b@main\n",
            "      - uses: 'a/b/c@master' # latest\n",
            "      - uses: docker://a/b:latest\n",
            "    container: node\n",
            "    container:\n      image: node:latest\n",
        ],
    );
    assert_silent(
        WORKFLOW,
        VERSION,
        &[
            "      - uses: a/b@v1\n",
            "      - uses: a/b@main # zizmor: ignore[unpinned-uses]\n",
            "      - uses: ./a\n",
            "      - uses: dtolnay/rust-toolchain@master\n",
            "    uses: a/b/.github/workflows/c.yml@main\n",
            "    container: node:24\n",
            "    container: ${{ matrix.image }}\n",
        ],
    );
}

#[test]
fn an_image_without_a_version_is_reported() {
    assert_fires(
        "Dockerfile",
        VERSION,
        &[
            "FROM alpine\n",
            "from --platform=linux/amd64 docker.io/library/golang:latest AS build\n",
            "FROM ghcr.io/a/b:latest\n",
        ],
    );
    assert_silent(
        "Dockerfile",
        VERSION,
        &[
            "FROM alpine:3.24\nFROM scratch\n",
            "FROM alpine:3.24 AS node\nFROM node\n",
            "FROM ghcr.io/a/b@sha256:0123\n",
            "FROM ${BASE}\nFROM base\nFROM localhost:5000/a:latest\n",
            "RUN echo \\\n  FROM alpine\n",
        ],
    );
    let manifest = |image: &str| format!("apiVersion: v1\nkind: Pod\nspec:\n  - image: {image}\n");
    assert_fires("pod.yaml", VERSION, &[&manifest("\"ghcr.io/a/b:latest\"")]);
    assert_silent(
        "pod.yaml",
        VERSION,
        &[
            &manifest("ghcr.io/a/b:1"),
            &manifest("a:latest"),
            &manifest("kind.local/a:latest"),
            "image: ghcr.io/a/b:latest\n",
        ],
    );
}

#[test]
fn a_secret_kept_in_an_image_is_reported() {
    assert_fires(
        "Dockerfile",
        "secret",
        &[
            "ARG NPM_TOKEN\n",
            "ENV DB_PASSWORD=hunter22\n",
            "ENV A=1 API_KEY \"k3y-of-mine\"\n",
        ],
    );
    assert_silent(
        "Dockerfile",
        "secret",
        &[
            "ARG TOKENIZER\nARG VERSION=1\n",
            "ENV SECRET_KEY=dummy-for-build\nENV API_KEY=\n",
            "ENV DB_PASSWORD_FILE=/run/secrets/db\n",
            "ENV A=1\nRUN --mount=type=secret,id=TOKEN true\n",
        ],
    );
}

#[test]
fn a_port_open_to_the_internet_is_reported() {
    const RULE: &str = "public-access";
    let rule = |port: u32, range: &str| {
        format!(
            "resource \"aws_security_group\" \"a\" {{\n  ingress {{\n    from_port = {port}\n    to_port = {port}\n    protocol = \"tcp\"\n    cidr_blocks = [\"{range}\"]\n  }}\n}}\n"
        )
    };
    let single = |kind: &str| {
        format!(
            "resource \"aws_security_group_rule\" \"a\" {{\n  type = \"{kind}\"\n  from_port = 0\n  to_port = 65535\n  cidr_blocks = [\"0.0.0.0/0\"]\n}}\n"
        )
    };
    assert_fires(
        "main.tf",
        RULE,
        &[
            &rule(22, "0.0.0.0/0"),
            &rule(5432, "::/0"),
            &single("ingress"),
            "resource \"aws_db_instance\" \"a\" {\n  publicly_accessible = true\n}\n",
        ],
    );
    assert_silent(
        "main.tf",
        RULE,
        &[
            &rule(443, "0.0.0.0/0"),
            &rule(22, "10.0.0.0/8"),
            &single("egress"),
            "resource \"aws_db_instance\" \"a\" {\n  publicly_accessible = false\n}\n",
        ],
    );
}

#[test]
fn broken_infrastructure_files_are_read_to_the_end() {
    let pieces = [
        "- ",
        "run: |",
        "uses: @main",
        "${{",
        "}}",
        ":",
        "\"",
        "'",
        "\n",
        "  ",
        "FROM ",
        "ENV",
        "ARG =",
        "ingress {",
        "\\",
        "é",
        "image: \"",
        "resource",
    ];
    for path in [WORKFLOW, "Dockerfile", "main.tf", "pod.yaml"] {
        for first in pieces {
            for second in pieces {
                lint(path, &format!("{first}{second}{first}"));
                lint(
                    path,
                    &format!("apiVersion: a:latest\n{second}\n{first}{second}"),
                );
            }
        }
    }
}

#[test]
fn a_statement_that_changes_every_row_is_reported() {
    let rule = "missing-where";
    assert_fires(
        "queries/users.sql",
        rule,
        &[
            "DELETE FROM users;\n",
            "delete from users",
            "UPDATE app.users AS u SET active = false;\n",
            "UPDATE users SET plan = (SELECT id FROM plans WHERE name = 'a');\n",
            "SELECT 1;\nUPDATE users SET active = false, plan = 1;\nSELECT 2 WHERE true;\n",
            "WITH a AS (DELETE FROM users RETURNING id) SELECT * FROM a WHERE id > 1;\n",
            "CREATE FUNCTION f() RETURNS void AS $$\nBEGIN\n  DELETE FROM users;\nEND;\n$$ LANGUAGE plpgsql;\n",
        ],
    );
    assert_silent(
        "queries/users.sql",
        rule,
        &[
            "DELETE FROM users WHERE id = 1;\n",
            "UPDATE users SET active = false WHERE true;\n",
            "UPDATE users SET active = false\nFROM plans\nWHERE plans.id = users.plan;\n",
            "DELETE FROM users ORDER BY id LIMIT 10;\n",
            "SELECT 1 FROM users FOR UPDATE;\n",
            "INSERT INTO a VALUES (1) ON CONFLICT (id) DO UPDATE SET b = 1;\n",
            "CREATE TRIGGER a BEFORE UPDATE ON users FOR EACH ROW EXECUTE FUNCTION f();\n",
            "CREATE TABLE a (b int REFERENCES c ON DELETE CASCADE ON UPDATE SET NULL);\n",
            "GRANT UPDATE, DELETE ON users TO app;\n",
            "SELECT 'DELETE FROM users;';\n-- DELETE FROM users;\n",
            "DELETE FROM temp_users;\n",
        ],
    );
    for path in [
        "migrations/a.sql",
        "tests/a.sql",
        "db/seed.sql",
        "db/0012_users.sql",
        "db/V3__users.sql",
    ] {
        assert_silent(path, rule, &["DELETE FROM users;\n"]);
    }
}

#[test]
fn repeated_sql_statements_take_linear_time() {
    let started = std::time::Instant::now();
    for part in [
        "DELETE FROM a ",
        "(DELETE FROM a ",
        "UPDATE a SET ",
        "UPDATE ",
    ] {
        crate::support::findings("a.sql", &part.repeat(5_000));
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn a_comment_that_another_tool_reads_is_no_prose() {
    let pin = "steps:\n  - uses: a/b@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n";
    assert_silent(".github/workflows/a.yml", "comment", &[pin]);
    assert_fires(
        "a.yml",
        "comment",
        &["a: 1 # v7.0.1 fixes it\n", "a: 1 # 12\n"],
    );
    let renovate = "# renovate: datasource=docker depName=a\nFROM a:1.2.3\n";
    assert_silent("Dockerfile", "comment", &[renovate]);
    let flux = "image: a/b:1.2.3 # {\"$imagepolicy\": \"flux-system:b\"}\n";
    assert_silent("a.yaml", "comment", &[flux]);
    let cover = "def a():  # pragma: no cover\n    b()\n";
    assert_silent("a.py", "comment", &[cover]);
    assert_fires("a.yaml", "comment", &["a: 1 # {braces} are prose\n"]);
    assert_fires("a.py", "suppression", &["f(a)  # nosemgrep: rule\n"]);
    assert_fires("a.toml", "suppression", &["key = \"a\" # gitleaks:allow\n"]);
    assert_fires("a.swift", "suppression", &["// swiftlint:disable rule\n"]);
}

#[test]
fn a_shellcheck_setting_stays_and_a_disabled_check_is_a_suppression() {
    let settings = [
        "# shellcheck source=lib/profile.sh\n. /etc/profile.d/a.sh\n",
        "# shellcheck shell=sh\nf\n",
    ];
    assert_silent("a.sh", "comment", &settings);
    assert_silent("a.sh", "suppression", &settings);
    let disabled = "# shellcheck shell=sh disable=SC2154 # set by run.sh\nf\n";
    assert_fires("a.sh", "suppression", &[disabled]);
    assert_fires("a.sh", "comment", &["# shellcheck is run by CI\nf\n"]);
}

#[test]
fn a_conditional_block_for_outlook_is_markup() {
    let blocks = [
        "<!--[if mso]>\n<v:rect/>\n<![endif]-->\n",
        "<!--[if !mso]><!-->\n<a>b</a>\n<!--<![endif]-->\n",
    ];
    assert_silent("a.html", "comment", &blocks);
    assert_fires("a.html", "comment", &["<!-- [mso] button -->\n<a>b</a>\n"]);
    assert_fires("a.py", "comment", &["f()  # [if mso]\n"]);
}

#[test]
fn a_workflow_script_is_read_as_shell() {
    let script = "jobs:\n  a:\n    steps:\n      - run: |\n          LINES\n      - uses: a/b@v1\n";
    let with = |lines: &str| script.replace("LINES", lines);
    let title = with("echo \"Pull request #$NUMBER # is\" ${{ a.b || 'c # d' }}");
    assert_silent(WORKFLOW, "comment", &[&title]);
    let heredoc = with("cat <<EOF\n          # Title\n          EOF\n          echo a");
    assert_silent(WORKFLOW, "comment", &[&heredoc]);
    for comment in ["# Why.\n          echo a", "echo a # Why."] {
        assert_fires(WORKFLOW, "comment", &[&with(comment)]);
        let found = lint(WORKFLOW, &with(comment));
        assert!(found.contains(&("comment", 5)), "{found:?}");
    }
    let manifest = "data:\n  README.md: |\n    # Title\n    issue #1 # b\n  a: \"b # c\"\n";
    assert_silent("a.yaml", "comment", &[manifest]);
}

#[test]
fn a_project_may_ask_for_hashes() {
    let commit = "0123456789abcdef".repeat(3)[..40].to_owned();
    let digest = format!("sha256:{}", "0123456789abcdef".repeat(4));
    let mut linter = xfmt_lint::Linter::default();
    linter.pins_by_hash = true;
    let mut count = |path: &str, source: &str| findings_of(&mut linter, path, source).len();
    for uses in [
        "a/b@v1",
        "a/b@main",
        "a/b@0123456",
        "a/b/.github/workflows/c.yml@v1",
        "docker://a/b:1",
    ] {
        assert_eq!(
            count(WORKFLOW, &format!("      - uses: {uses}\n")),
            1,
            "{uses}"
        );
    }
    let fine = [
        format!("a/b@{commit}  # v1"),
        format!("docker://a/b:1@{digest}"),
        "./a".to_owned(),
    ];
    for uses in fine {
        assert_eq!(
            count(WORKFLOW, &format!("      - uses: {uses}\n")),
            0,
            "{uses}"
        );
    }
    assert_eq!(count(WORKFLOW, "    container:\n      image: node:24\n"), 1);
    assert_eq!(
        count("Dockerfile", "FROM node:24 AS a\nCOPY --from=b:1 /c /c\n"),
        2
    );
    let stages = format!(
        "FROM node:24@{digest} AS a\nFROM scratch\nCOPY --from=a /c /c\nCOPY --from=0 /d /d\n"
    );
    assert_eq!(count("Dockerfile", &stages), 0);
    for hidden in [
        "FROM a:${B}",
        "FROM $A",
        "FROM a-${B} AS a",
        "COPY --from=a:$B /c /c",
        "RUN --mount=type=bind,from=a:1,target=/a true",
        "RUN --mount=type=bind,from=a:$B,target=/a true",
    ] {
        assert_eq!(
            count("Dockerfile", &format!("ARG A=b:1\nARG B\n{hidden}\n")),
            1,
            "{hidden}"
        );
    }
    let chosen = format!(
        "ARG B\nARG C=node:24@{digest}\nFROM scratch AS a-arm64\nFROM a-${{B}} AS a\nFROM $C\nCOPY --from=a /c /c\n"
    );
    assert_eq!(count("Dockerfile", &chosen), 0);
}

#[test]
fn a_build_script_reads_what_cargo_tells_it() {
    let read = "fn a() -> Option<String> {\n    std::env::var(\"CARGO_CFG_TARGET_OS\").ok()\n}\n";
    assert_fires("a.rs", "scattered-environment", &[read]);
    assert_silent("build.rs", "scattered-environment", &[read]);
}
