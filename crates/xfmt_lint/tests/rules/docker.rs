use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, findings, lint};

#[track_caller]
fn fires(rule: &str, sources: &[&str]) {
    assert_fires("Dockerfile", rule, sources);
}

#[track_caller]
fn silent(rule: &str, sources: &[&str]) {
    assert_silent("Dockerfile", rule, sources);
}

#[test]
fn a_download_that_nothing_checks_is_reported() {
    fires(
        "unverified-download",
        &[
            "FROM a:1\nADD https://a.b/c /c\n",
            "FROM a:1\nadd --chmod=755 \\\n  http://a.b/c /c\n",
        ],
    );
    silent(
        "unverified-download",
        &[
            "FROM a:1\nADD --checksum=sha256:0123 https://a.b/c /c\n",
            "FROM a:1\nADD https://a.b/c.git#v1 /c\nADD https://a.b/c.git?ref=v1 /c\n",
            "FROM a:1\nADD a.tar.gz /c\nRUN echo ADD https://a.b/c /c\n",
        ],
    );
}

#[test]
fn an_install_that_asks_a_question_is_reported() {
    fires(
        "interactive-install",
        &[
            "FROM a:1\nRUN apt-get update && apt-get install curl\n",
            "FROM a:1\nRUN a && \\\n  sudo apt-get -f install\n",
            "FROM a:1\nRUN <<EOF\nset -e\ndnf install curl\nEOF\n",
        ],
    );
    silent(
        "interactive-install",
        &[
            "FROM a:1\nRUN apt-get install -y a && apt-get -qqy install b && apt-get -qq install c\n",
            "FROM a:1\nRUN yum --assumeyes install a && apt-get install $OPTIONS a\n",
            "FROM a:1\nRUN yes | apt-get install a\n",
            "FROM a:1\nRUN echo 'APT::Get::Assume-Yes \"true\";' > /a\nRUN apt-get install a\n",
            "FROM a:1\nRUN echo apt-get install a\nRUN <<EOF python\napt-get install a\nEOF\n",
        ],
    );
    let heredoc = lint("Dockerfile", "FROM a:1\nRUN <<EOF\na\napt install b\nEOF\n");
    assert!(heredoc.contains(&("interactive-install", 4)), "{heredoc:?}");
    let continued = lint("Dockerfile", "FROM a:1\nRUN a \\\n  && apt install b\n");
    assert!(
        continued.contains(&("interactive-install", 3)),
        "{continued:?}"
    );
}

#[test]
fn a_package_list_in_a_layer_of_its_own_is_reported() {
    let rule = "stale-package-list";
    fires(
        rule,
        &["FROM a:1\nRUN apt-get update\nRUN apt-get install -y a\n"],
    );
    silent(
        rule,
        &[
            "FROM a:1\nRUN apt-get update && apt-get install -y a\nRUN apt-get install -y b\n",
            "FROM a:1\nRUN apt-get update\nRUN apt-get update && apt-get install -y a\n",
            "FROM a:1\nRUN apt-get update\nFROM b:1\nRUN apt-get install -y a\n",
            "FROM a:1\nRUN apt-get update\n",
        ],
    );
}

#[test]
fn a_line_that_only_changes_its_own_shell_is_reported() {
    let rule = "useless-expression";
    fires(
        rule,
        &[
            "FROM a:1\nRUN cd /a\n",
            "FROM a:1\nRUN export A=1 && B=2\n",
            "FROM a:1\nRUN set -ex \\\n  chmod +x /a\n",
        ],
    );
    silent(
        rule,
        &[
            "FROM a:1\nRUN cd /a && make\nRUN A=$(make)\nRUN set -e; make\n",
            "FROM a:1\nRUN export > /a\nRUN ulimit -a\nRUN [\"cd\", \"/a\"]\n",
        ],
    );
}

#[test]
fn a_program_that_a_shell_starts_is_reported() {
    let rule = "shell-entrypoint";
    fires(rule, &["FROM a:1\nENTRYPOINT /a --b\n"]);
    silent(
        rule,
        &[
            "FROM a:1\nENTRYPOINT [\"/a\"]\nCMD /a --b\n",
            "FROM a:1\nENTRYPOINT exec /a\nFROM a:1\nENTRYPOINT /a $B\nFROM a:1\nENTRYPOINT a && b\n",
        ],
    );
    fires(
        "invalid-value",
        &["FROM a:1\nCMD ['a', 'b']\n", "FROM a:1\nCMD [\"a\",]\n"],
    );
    silent(
        "invalid-value",
        &["FROM a:1\nCMD [\"a\"]\nFROM a:1\nCMD [ -f /a ]\n"],
    );
}

#[test]
fn a_command_or_a_stage_that_another_replaces_is_reported() {
    let rule = "redefinition";
    fires(
        rule,
        &[
            "FROM a:1\nCMD [\"a\"]\nCMD [\"b\"]\n",
            "FROM a:1 AS b\nFROM a:1 as B\n",
        ],
    );
    silent(
        rule,
        &["FROM a:1 AS b\nCMD [\"a\"]\nFROM b AS c\nCMD [\"a\"]\nENTRYPOINT [\"d\"]\n"],
    );
}

#[test]
fn a_stage_that_does_not_exist_is_reported() {
    let rule = "undefined-name";
    fires(
        rule,
        &[
            "FROM a:1 AS build\nFROM b:1\nCOPY --from=biuld /a /a\n",
            "FROM a:1 AS build\nFROM b:1\nCOPY --from=1 /a /a\n",
            "FROM b:1\nCOPY --from=late /a /a\nFROM a:1 AS late\n",
            "FROM a:1 AS build\nFROM b:1\nRUN --mount=from=buil,target=/a true\n",
        ],
    );
    silent(
        rule,
        &[
            "FROM a:1 AS build\nFROM b:1\nCOPY --from=Build /a /a\nCOPY --from=0 /a /a\n",
            "FROM a:1 AS build\nFROM b:1\nCOPY --from=nginx:1 /a /a\nCOPY --from=context /a /a\n",
        ],
    );
}

#[test]
fn an_argument_that_a_stage_can_not_see_is_reported() {
    let rule = "undefined-name";
    fires(
        rule,
        &[
            "ARG V=1\nFROM a:$V\nRUN install a=${V}\n",
            "FROM a:$V\n",
            "ARG V=1\nFROM a:1\nCOPY $V /a\n",
        ],
    );
    silent(
        rule,
        &[
            "ARG V=1\nFROM a:$V\nARG V\nRUN install a=${V}\n",
            "ARG V=1\nFROM a:$V AS b\nARG V\nFROM b\nRUN install a=${V}\n",
            "ARG NODE_VERSION=1\nFROM node:$NODE_VERSION\nRUN echo $NODE_VERSION\n",
            "ARG V=1\nFROM a:1\nRUN V=2 && echo $V\nRUN echo '$V' \\$V\nRUN echo ${V:-1}\n",
            "FROM --platform=$BUILDPLATFORM a:1\nRUN echo $HOME\n",
            "ARG V=1\nFROM a:1\nCMD echo $V\n",
        ],
    );
}

#[test]
fn broken_dockerfiles_are_read_to_the_end_in_linear_time() {
    let started = Instant::now();
    for part in [
        "FROM a AS b\n",
        "RUN $(",
        "RUN \"$A ",
        "COPY --from=a b c\n",
        "CMD [\n",
        "ENV A\n",
        "RUN --mount=from=,from= a\n",
        "ARG A\n",
        "RUN apt update\n",
        "ADD http://\n",
    ] {
        findings("Dockerfile", &part.repeat(3_000));
        findings(
            "Dockerfile",
            &format!("ARG A\nFROM a\nRUN {}", part.repeat(3_000)),
        );
        findings("Dockerfile", part);
    }
    assert!(started.elapsed() < Duration::from_secs(20));
}
